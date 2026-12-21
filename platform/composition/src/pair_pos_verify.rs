use crate::http_scope::BusinessScopeSlugs;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use erpx_identity_access_server::public::{
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    field_sharing::{
        transport_command_not_found, verify_pair_command, CommandCallerBinding, CommandIntent,
        CommandReceipt,
        CommandStatus, CommandTransportOutcome, FieldAccessGrant, FieldRevocationTombstone,
        FieldSharingError, FieldSharingPolicy, InstallationPair, InstallationPairRepository,
        PairAppGrant, PairCommandRepository, PairCommandTransport, PairFuture, PgFieldSharing,
        PublicationRegistry, TransportReply,
    },
    work_context::{assignment_applies, HoldingWorkspaceRequest},
    AccountPolicy, RequestAudience,
};
use erpx_identity_access_server::public::pair_inbox_sync::InboxSyncOutcome;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use sqlx::PgConnection;
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

fn pair_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INSTALLATION_PAIR_NOT_FOUND",
        "Installation pair not found for this Company.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PAIR_VERIFY_SCOPE_MISMATCH",
        "The pair command is outside the current authorized workspace.",
    )
}

fn destination_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAIR_DESTINATION_UNAVAILABLE",
        "The destination installation is unavailable.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn business(error: FieldSharingError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => destination_unavailable(),
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosPairVerifyActor {
    pub user_id: UserId,
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub assignment_id: AssignmentId,
    pub assignment_company_id: CompanyId,
    pub assignment_applies: bool,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub expires_at: i64,
}

impl PosPairVerifyActor {
    pub fn from_context(current: &AuthorizedWorkContext) -> Self {
        let selected = current.selection();
        let workspace = selected.workspace();
        let assignment = selected.assignment();
        Self {
            user_id: current.user_id().clone(),
            holding_id: current.holding_id().clone(),
            company_id: workspace.company_id.clone(),
            branch_id: workspace.branch_id.clone(),
            department_id: workspace.department_id.clone(),
            assignment_id: assignment.id.clone(),
            assignment_company_id: assignment.company_id.clone(),
            assignment_applies: assignment_applies(assignment, workspace),
            permissions: current.command_iam_metadata().permissions.clone(),
            modules: current.modules().to_vec(),
            expires_at: current.expires_at(),
        }
    }

    pub fn require_current(&self, now: i64) -> Result<(), BusinessError> {
        if now >= self.expires_at {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "WORK_AUTHORITY_EXPIRED",
                "Your work authority expired. Review your current access.",
            ));
        }
        if !self.permissions.iter().any(|value| value == "pos.read") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ));
        }
        if !self.assignment_applies || self.assignment_company_id != self.company_id {
            return Err(scope_mismatch());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosPairStatus {
    pub command_id: String,
    pub pair_id: String,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub holding_id: HoldingId,
    pub user_id: UserId,
    pub status: CommandStatus,
    pub payload_hash: String,
    pub checked_at: i64,
    pub receipt: Option<CommandReceipt>,
    pub held: Option<String>,
    pub inbox: InboxSyncOutcome,
}

fn require_pair_status_access(
    actor: &PosPairVerifyActor,
    pair_id: &str,
    intent: &CommandIntent,
    pair: &InstallationPair,
    binding: &CommandCallerBinding,
    receipt: Option<&CommandReceipt>,
) -> Result<(), BusinessError> {
    if binding.command_id != intent.command_id
        || binding.pair_id != intent.pair_id
        || binding.company_id != intent.company_id
        || binding.holding_id != pair.holding_id
        || binding.company_id != actor.company_id
        || binding.holding_id != actor.holding_id
        || actor.branch_id.as_ref() != Some(&binding.branch_id)
        || actor.user_id != binding.user_id
    {
        return Err(pair_not_found());
    }
    if intent.pair_id.as_str() != pair_id || pair.id.as_str() != pair_id {
        return Err(pair_not_found());
    }
    if pair.company_id != intent.company_id
        || actor.company_id != intent.company_id
        || actor.holding_id != pair.holding_id
    {
        return Err(pair_not_found());
    }
    if let Some(receipt) = receipt {
        if receipt.pair_id.as_str() != pair_id || receipt.command_id != intent.command_id {
            return Err(pair_not_found());
        }
    }
    Ok(())
}

fn status_from_outcome(
    binding: &CommandCallerBinding,
    intent: &CommandIntent,
    outcome: CommandTransportOutcome,
    inbox: InboxSyncOutcome,
    now: i64,
) -> Result<PosPairStatus, BusinessError> {
    if outcome.command_id != intent.command_id || outcome.payload_hash != intent.payload_hash {
        return Err(scope_mismatch());
    }
    if let Some(receipt) = &outcome.receipt {
        if receipt.command_id != intent.command_id || receipt.pair_id != intent.pair_id {
            return Err(pair_not_found());
        }
    }
    let checked_at = outcome
        .receipt
        .as_ref()
        .map_or(now, |receipt| receipt.checked_at);
    Ok(PosPairStatus {
        command_id: intent.command_id.clone(),
        pair_id: intent.pair_id.as_str().to_owned(),
        company_id: binding.company_id.clone(),
        branch_id: Some(binding.branch_id.clone()),
        holding_id: binding.holding_id.clone(),
        user_id: binding.user_id.clone(),
        status: outcome.status,
        payload_hash: intent.payload_hash.clone(),
        checked_at,
        receipt: outcome.receipt,
        held: outcome.held,
        inbox,
    })
}

pub async fn verify_pos_pair_status<R, T>(
    repository: &mut R,
    transport: &mut T,
    actor: &PosPairVerifyActor,
    pair_id: &str,
    command_id: &str,
    now: i64,
) -> Result<PosPairStatus, BusinessError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
    T: PairCommandTransport<Error = FieldSharingError>,
{
    actor.require_current(now)?;
    if !valid_id(pair_id) || RecordId::new(pair_id).is_err() {
        return Err(pair_not_found());
    }
    if !valid_id(command_id) {
        return Err(transport_command_not_found());
    }
    let intent = repository
        .load_command_intent(command_id)
        .await
        .map_err(business)?
        .ok_or_else(transport_command_not_found)?;
    let pair = repository
        .load_pair(intent.pair_id.as_str())
        .await
        .map_err(business)?
        .ok_or_else(pair_not_found)?;
    let receipt = repository
        .load_command_receipt(command_id)
        .await
        .map_err(business)?;
    let binding = repository
        .load_command_caller_binding(command_id)
        .await
        .map_err(business)?
        .ok_or_else(pair_not_found)?;
    require_pair_status_access(actor, pair_id, &intent, &pair, &binding, receipt.as_ref())?;
    let outcome = verify_pair_command(repository, transport, command_id, now)
        .await
        .map_err(business)?;
    status_from_outcome(
        &binding,
        &intent,
        outcome,
        InboxSyncOutcome::not_attempted(&intent.command_id),
        now,
    )
}

async fn pool_for_pair(
    holdings: &BTreeMap<String, DatabasePool>,
    pair_id: &str,
) -> Result<DatabasePool, BusinessError> {
    let mut failed = false;
    for pool in holdings.values() {
        let pair_id = pair_id.to_owned();
        let found = PgUnitOfWork::new(pool.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let pair_id = pair_id.clone();
                Box::pin(async move {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    Ok(InstallationPairRepository::load_pair(&mut repo, &pair_id)
                        .await?
                        .is_some())
                })
            })
            .await;
        match found {
            Ok(true) => return Ok(pool.clone()),
            Ok(false) => {}
            Err(_) => failed = true,
        }
    }
    if failed {
        Err(destination_unavailable())
    } else {
        Err(pair_not_found())
    }
}

async fn load_status_facts(
    pool: &DatabasePool,
    command_id: &str,
) -> Result<
    (
        Option<CommandIntent>,
        Option<InstallationPair>,
        Option<CommandReceipt>,
        Option<CommandCallerBinding>,
    ),
    BusinessError,
> {
    let owned = command_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let owned = owned.clone();
            Box::pin(async move {
                let mut repo = PgFieldSharing::new(&mut *connection);
                let intent = repo.load_command_intent(&owned).await?;
                let pair = match &intent {
                    Some(intent) => {
                        PairCommandRepository::load_pair(&mut repo, intent.pair_id.as_str()).await?
                    }
                    None => None,
                };
                let receipt = repo.load_command_receipt(&owned).await?;
                let binding = repo.load_command_caller_binding(&owned).await?;
                Ok((intent, pair, receipt, binding))
            })
        })
        .await
        .map_err(business)
}

pub struct PosPairVerifyBackend {
    holdings: BTreeMap<String, DatabasePool>,
    bridge: crate::pair_inbox_bridge::PairInboxBridge,
}

impl PosPairVerifyBackend {
    pub fn new(
        holdings: BTreeMap<String, DatabasePool>,
        pair_backend: Arc<crate::pair_command_transport::PairCommandBackend>,
    ) -> Self {
        Self {
            holdings,
            bridge: crate::pair_inbox_bridge::PairInboxBridge::new(pair_backend),
        }
    }

    pub async fn verify_status(
        &self,
        actor: &PosPairVerifyActor,
        pair_id: &str,
        command_id: &str,
        now: i64,
    ) -> Result<PosPairStatus, BusinessError> {
        actor.require_current(now)?;
        if !valid_id(pair_id) || RecordId::new(pair_id).is_err() {
            return Err(pair_not_found());
        }
        if !valid_id(command_id) {
            return Err(transport_command_not_found());
        }
        let pool = pool_for_pair(&self.holdings, pair_id).await?;
        let (intent, pair, receipt, binding) = load_status_facts(&pool, command_id).await?;
        let intent = intent.ok_or_else(transport_command_not_found)?;
        let pair = pair.ok_or_else(pair_not_found)?;
        let binding = binding.ok_or_else(pair_not_found)?;
        require_pair_status_access(actor, pair_id, &intent, &pair, &binding, receipt.as_ref())?;
        let inbox_actor = crate::pair_pos_inbox::status_actor(actor, now);
        let scope = crate::pair_pos_inbox::status_scope(&binding);
        let (outcome, inbox) = self
            .bridge
            .verify_and_sync_typed(
                pool.clone(),
                pair_id,
                command_id,
                &inbox_actor,
                &scope,
                now,
            )
            .await?;
        let (intent, pair, stored, binding) = load_status_facts(&pool, command_id).await?;
        let intent = intent.ok_or_else(transport_command_not_found)?;
        let pair = pair.ok_or_else(pair_not_found)?;
        let binding = binding.ok_or_else(pair_not_found)?;
        require_pair_status_access(actor, pair_id, &intent, &pair, &binding, stored.as_ref())?;
        status_from_outcome(&binding, &intent, outcome, inbox, now)
    }
}

#[derive(Clone, Copy)]
struct VerifySources;

impl HoldingWorkSourcePreparation for VerifySources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

pub struct PosPairVerifyTarget {
    pub host: String,
    pub holding_id: HoldingId,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
}

pub struct PosPairVerifyHttpState {
    backend: Arc<PosPairVerifyBackend>,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: BTreeMap<String, PosPairVerifyTarget>,
}

pub fn pos_pair_status_router(
    backend: Arc<PosPairVerifyBackend>,
    targets: Vec<PosPairVerifyTarget>,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
) -> Result<Router, BusinessError> {
    let mut by_host = BTreeMap::new();
    for target in targets {
        if by_host.insert(target.host.clone(), target).is_some() {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "PAIR_VERIFY_TARGET_INVALID",
                "The pair status targets are invalid.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/pos/pair-commands/{pair_id}/{command_id}/status",
            get(status_handler),
        )
        .with_state(Arc::new(PosPairVerifyHttpState {
            backend,
            policy,
            scopes,
            targets: by_host,
        })))
}

async fn status_handler(
    State(state): State<Arc<PosPairVerifyHttpState>>,
    Path((pair_id, command_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    match verify_request(&state, &pair_id, &command_id, &headers).await {
        Ok(status) => Json(status_json(&status)).into_response(),
        Err(error) => error_response(error),
    }
}

async fn verify_request(
    state: &PosPairVerifyHttpState,
    pair_id: &str,
    command_id: &str,
    headers: &HeaderMap,
) -> Result<PosPairStatus, BusinessError> {
    let inbound = parse_inbound_account_request(&state.policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(not_found());
    }
    let host = inbound.host().to_owned();
    let target = state.targets.get(host.as_str()).ok_or_else(not_found)?;
    let holding = target.holding_id.clone();
    let authorizer = target.authorizer.clone();
    let (branch_slug, department_slug) = state.scopes.slugs(headers)?;
    let company = unique_request_header(headers, "x-erpx-context-company")?
        .filter(|value| valid_id(value))
        .ok_or_else(scope_mismatch)?;
    let company = CompanyId::new(company)?;
    let captured = headers.clone();
    let input_company = company.clone();
    let input_branch = branch_slug.clone();
    let input_department = department_slug.clone();
    let actor = authorizer
        .execute_with_sources_deferred(
            host.as_str(),
            inbound.into_proof(),
            move || {
                if unique_request_header(&captured, "x-erpx-context-company")?
                    .is_some_and(|value| value != input_company.as_str())
                {
                    return Err(scope_mismatch());
                }
                Ok(HoldingWorkspaceRequest {
                    company_id: input_company.clone(),
                    branch_slug: input_branch.clone(),
                    department_slug: input_department.clone(),
                    expected: None,
                    mutation: false,
                })
            },
            WorkAuthorizationRequest {
                permission: "pos.read".into(),
                module: Some("pos".into()),
                destination: "pos".into(),
                api: true,
            },
            VerifySources,
            move |_connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(scope_mismatch().into());
                    }
                    current.require_permission("pos.read")?;
                    Ok(PosPairVerifyActor::from_context(current))
                })
            },
        )
        .await
        .map_err(business)?;
    state
        .backend
        .verify_status(&actor, pair_id, command_id, now_millis())
        .await
}

fn status_json(status: &PosPairStatus) -> serde_json::Value {
    serde_json::json!({
        "commandId": status.command_id,
        "pairId": status.pair_id,
        "companyId": status.company_id.as_str(),
        "branchId": status.branch_id.as_ref().map(|value| value.as_str()),
        "holdingId": status.holding_id.as_str(),
        "userId": status.user_id.as_str(),
        "status": status.status.as_str(),
        "payloadHash": status.payload_hash,
        "checkedAt": status.checked_at,
        "receipt": status.receipt.as_ref().map(|receipt| serde_json::json!({
            "outcome": receipt.outcome.as_str(),
            "reason": receipt.reason,
            "recordedAt": receipt.recorded_at,
            "checkedAt": receipt.checked_at,
        })),
        "held": status.held,
        "inboxSync": serde_json::json!({
            "outcome": status.inbox.outcome_str(),
            "code": status.inbox.code(),
            "caseOpened": status.inbox.case_opened(),
            "commandId": status.inbox.command_id(),
        }),
    })
}

fn error_response(error: BusinessError) -> Response {
    (
        StatusCode::from_u16(match error.kind {
            FailureKind::InvalidInput => 422,
            FailureKind::Unauthenticated => 401,
            FailureKind::Forbidden => 403,
            FailureKind::NotFound => 404,
            FailureKind::Conflict => 409,
            FailureKind::Unavailable => 503,
        })
        .unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::field_sharing::{
        CommandEnvelope, CommandStatus, FieldSharingKey, InstallationId, PairState, ProjectedField,
        ReceiptOutcome, SharingDisposition,
    };
    use erpx_platform_shared_server::public::UserId;

    fn revision() -> String {
        "a".repeat(64)
    }

    fn pair() -> InstallationPair {
        InstallationPair {
            id: RecordId::new("pair-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            initiator_company_id: CompanyId::new("company-1").unwrap(),
            peer_company_id: CompanyId::new("company-1").unwrap(),
            initiator_installation_id: InstallationId::new("install-a").unwrap(),
            peer_installation_id: InstallationId::new("install-b").unwrap(),
            peer_fingerprint: "b".repeat(64),
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: revision(),
            state: PairState::Active,
            version: 2,
            initiator_person_id: "person-initiator".to_owned(),
            initiator_user_id: UserId::new("user-initiator").unwrap(),
            peer_approver_person_id: Some("person-peer".to_owned()),
            peer_approver_user_id: Some(UserId::new("user-peer").unwrap()),
            proposed_at: 100,
            effective_at: Some(200),
            expires_at: None,
            decided_at: Some(200),
            terminal_at: None,
        }
    }

    fn key() -> FieldSharingKey {
        FieldSharingKey {
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
        }
    }

    fn policy() -> FieldSharingPolicy {
        FieldSharingPolicy {
            pair_id: RecordId::new("pair-1").unwrap(),
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
            sharing: SharingDisposition::Shareable,
            purpose: "charge".to_owned(),
            approver_person_id: "person-peer".to_owned(),
            effective_at: 150,
            grant_revision: revision(),
            version: 1,
            field_class: None,
            fresh_until: Some(i64::MAX / 2),
        }
    }

    fn intent() -> CommandIntent {
        CommandIntent {
            target: None,
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            payload_hash: "b".repeat(64),
            grant_revision: revision(),
            prepared_at: 200,
            sent_at: Some(200),
            fields: vec![ProjectedField {
                key: key(),
                value: 1500,
                masked: false,
            }],
        }
    }

    fn receipt() -> CommandReceipt {
        CommandReceipt {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload_hash: "b".repeat(64),
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 300,
            checked_at: 300,
        }
    }

    fn actor() -> PosPairVerifyActor {
        PosPairVerifyActor {
            user_id: UserId::new("user-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: Some(RecordId::new("branch-1").unwrap()),
            department_id: None,
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            assignment_company_id: CompanyId::new("company-1").unwrap(),
            assignment_applies: true,
            permissions: vec!["pos.read".to_owned()],
            modules: vec!["pos".to_owned()],
            expires_at: 10_000,
        }
    }

    #[derive(Default)]
    struct FakeRepo {
        pair: Option<InstallationPair>,
        policies: Vec<FieldSharingPolicy>,
        intents: Vec<CommandIntent>,
        receipts: Vec<CommandReceipt>,
        bindings: Vec<CommandCallerBinding>,
    }

    fn binding() -> CommandCallerBinding {
        CommandCallerBinding {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            branch_id: RecordId::new("branch-1").unwrap(),
            user_id: UserId::new("user-1").unwrap(),
            submitted_at: 200,
        }
    }

    fn repo() -> FakeRepo {
        FakeRepo {
            pair: Some(pair()),
            policies: vec![policy()],
            intents: vec![intent()],
            receipts: Vec::new(),
            bindings: vec![binding()],
        }
    }

    impl PairCommandRepository for FakeRepo {
        type Error = FieldSharingError;

        fn load_pair<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
            Box::pin(async move {
                Ok(match &self.pair {
                    Some(row) if row.id.as_str() == pair_id => Some(row.clone()),
                    _ => None,
                })
            })
        }

        fn load_app_grants<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<PairAppGrant>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn load_policies<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
            Box::pin(async move { Ok(self.policies.clone()) })
        }

        fn load_publication_registry<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<PublicationRegistry>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }

        fn load_field_access<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldAccessGrant>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn load_revocation_tombstones<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn load_command_intent<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandIntent>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .intents
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }

        fn save_command_intent<'a>(
            &'a mut self,
            intent: &'a CommandIntent,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                match self
                    .intents
                    .iter_mut()
                    .find(|row| row.command_id == intent.command_id)
                {
                    Some(row) => *row = intent.clone(),
                    None => self.intents.push(intent.clone()),
                }
                Ok(())
            })
        }

        fn load_command_caller_binding<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandCallerBinding>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .bindings
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }

        fn load_command_receipt<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .receipts
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }

        fn save_command_receipt<'a>(
            &'a mut self,
            receipt: &'a CommandReceipt,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                if !self
                    .receipts
                    .iter()
                    .any(|row| row.command_id == receipt.command_id)
                {
                    self.receipts.push(receipt.clone());
                }
                Ok(())
            })
        }
    }

    #[derive(Default)]
    struct FakeTransport {
        sent: Vec<CommandEnvelope>,
        lookups: Vec<String>,
        receipt: Option<CommandReceipt>,
        fail_lookup: bool,
    }

    impl PairCommandTransport for FakeTransport {
        type Error = FieldSharingError;

        fn send<'a>(
            &'a mut self,
            envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            Box::pin(async move {
                self.sent.push(envelope.clone());
                match &self.receipt {
                    Some(receipt) => Ok(TransportReply::Receipt(receipt.clone())),
                    None => Ok(TransportReply::Unknown),
                }
            })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                self.lookups.push(command_id.to_owned());
                if self.fail_lookup {
                    return Err(business_error().into());
                }
                Ok(self.receipt.clone())
            })
        }
    }

    fn business_error() -> BusinessError {
        BusinessError::new(
            FailureKind::Unavailable,
            "PAIR_TRANSPORT_UNAVAILABLE",
            "The peer installation did not answer.",
        )
    }

    #[tokio::test]
    async fn verify_confirms_by_lookup_only_and_never_sends() {
        let mut repo = repo();
        let mut transport = FakeTransport {
            receipt: Some(receipt()),
            ..FakeTransport::default()
        };
        let status = verify_pos_pair_status(
            &mut repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap();
        assert_eq!(status.status, CommandStatus::Confirmed);
        assert_eq!(status.company_id.as_str(), "company-1");
        assert_eq!(
            status.branch_id.as_ref().map(|value| value.as_str()),
            Some("branch-1")
        );
        assert_eq!(status.holding_id.as_str(), "holding-1");
        assert_eq!(status.user_id.as_str(), "user-1");
        assert_eq!(status.checked_at, 400);
        assert_eq!(status.receipt.as_ref().unwrap().checked_at, 400);
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn verify_held_status_json_carries_held_code() {
        let mut repo1 = repo();
        repo1.policies[0].fresh_until = Some(300);
        let mut transport = FakeTransport {
            receipt: Some(receipt()),
            ..FakeTransport::default()
        };
        let status = verify_pos_pair_status(
            &mut repo1,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap();
        assert_eq!(status.status, CommandStatus::Confirmed);
        assert_eq!(
            status.held.as_deref(),
            Some("FIELD_SHARING_POLICY_EXPIRED")
        );
        assert_eq!(repo1.receipts.len(), 1);
        assert!(transport.sent.is_empty());
        let json = status_json(&status);
        assert_eq!(json["held"], "FIELD_SHARING_POLICY_EXPIRED");
        assert_eq!(json["status"], "confirmed");

        let mut repo2 = repo();
        let mut transport = FakeTransport {
            receipt: Some(receipt()),
            ..FakeTransport::default()
        };
        let status = verify_pos_pair_status(
            &mut repo2,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap();
        assert_eq!(status.held, None);
        assert!(status_json(&status)["held"].is_null());
    }

    #[tokio::test]
    async fn verify_awaiting_when_peer_has_no_receipt() {
        let mut repo = repo();
        let mut transport = FakeTransport::default();
        let status = verify_pos_pair_status(
            &mut repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap();
        assert_eq!(status.status, CommandStatus::AwaitingOutcome);
        assert_eq!(status.checked_at, 400);
        assert!(status.receipt.is_none());
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn verify_lookup_failure_stays_awaiting() {
        let mut repo = repo();
        let mut transport = FakeTransport {
            fail_lookup: true,
            ..FakeTransport::default()
        };
        let status = verify_pos_pair_status(
            &mut repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap();
        assert_eq!(status.status, CommandStatus::AwaitingOutcome);
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
    }

    #[tokio::test]
    async fn verify_stored_receipt_short_circuits_without_lookup() {
        let mut repo = repo();
        repo.receipts = vec![receipt()];
        let mut transport = FakeTransport::default();
        let status = verify_pos_pair_status(
            &mut repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap();
        assert_eq!(status.status, CommandStatus::Confirmed);
        assert_eq!(status.checked_at, 300);
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
    }

    #[tokio::test]
    async fn verify_not_yet_sent_intent_stays_not_yet_sent() {
        let mut repo = repo();
        repo.intents[0].sent_at = None;
        let mut transport = FakeTransport::default();
        let status = verify_pos_pair_status(
            &mut repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap();
        assert_eq!(status.status, CommandStatus::NotYetSent);
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
    }

    #[tokio::test]
    async fn verify_rejects_cross_pair_without_transport() {
        let mut repo = repo();
        let mut transport = FakeTransport {
            receipt: Some(receipt()),
            ..FakeTransport::default()
        };
        let error = verify_pos_pair_status(
            &mut repo,
            &mut transport,
            &actor(),
            "pair-2",
            "cmd-0001",
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn verify_rejects_other_company_caller_without_transport() {
        let mut repo = repo();
        let mut transport = FakeTransport {
            receipt: Some(receipt()),
            ..FakeTransport::default()
        };
        let mut actor = actor();
        actor.company_id = CompanyId::new("company-2").unwrap();
        actor.assignment_company_id = CompanyId::new("company-2").unwrap();
        let error =
            verify_pos_pair_status(&mut repo, &mut transport, &actor, "pair-1", "cmd-0001", 400)
                .await
                .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
    }

    #[tokio::test]
    async fn verify_rejects_unrelated_stored_receipt_without_transport() {
        let mut repo = repo();
        let mut stored = receipt();
        stored.pair_id = RecordId::new("pair-2").unwrap();
        repo.receipts = vec![stored];
        let mut transport = FakeTransport::default();
        let error = verify_pos_pair_status(
            &mut repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn verify_rejects_unknown_command_without_transport() {
        let mut repo = repo();
        let mut transport = FakeTransport::default();
        let error = verify_pos_pair_status(
            &mut repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-missing",
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAIR_COMMAND_NOT_FOUND");
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
    }

    #[tokio::test]
    async fn verify_rejects_expired_actor_without_transport() {
        let mut repo = repo();
        let mut transport = FakeTransport::default();
        let mut actor = actor();
        actor.expires_at = 400;
        let error =
            verify_pos_pair_status(&mut repo, &mut transport, &actor, "pair-1", "cmd-0001", 400)
                .await
                .unwrap_err();
        assert_eq!(error.code, "WORK_AUTHORITY_EXPIRED");
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
    }

    #[tokio::test]
    async fn verify_rejects_actor_without_pos_read() {
        let mut repo = repo();
        let mut transport = FakeTransport::default();
        let mut actor = actor();
        actor.permissions = Vec::new();
        let error =
            verify_pos_pair_status(&mut repo, &mut transport, &actor, "pair-1", "cmd-0001", 400)
                .await
                .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
    }

    #[tokio::test]
    async fn verify_rejects_branch_assignment_mismatch() {
        let mut repo = repo();
        let mut transport = FakeTransport::default();
        let mut actor = actor();
        actor.assignment_applies = false;
        let error =
            verify_pos_pair_status(&mut repo, &mut transport, &actor, "pair-1", "cmd-0001", 400)
                .await
                .unwrap_err();
        assert_eq!(error.code, "PAIR_VERIFY_SCOPE_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
    }

    #[tokio::test]
    async fn verify_rejects_unrelated_peer_receipt() {
        let mut repo = repo();
        let mut foreign = receipt();
        foreign.pair_id = RecordId::new("pair-2").unwrap();
        let mut transport = FakeTransport {
            receipt: Some(foreign),
            ..FakeTransport::default()
        };
        let error = verify_pos_pair_status(
            &mut repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn verify_rejects_missing_caller_binding_without_transport() {
        let mut repo = repo();
        repo.bindings.clear();
        let mut transport = FakeTransport {
            receipt: Some(receipt()),
            ..FakeTransport::default()
        };
        let error = verify_pos_pair_status(
            &mut repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn verify_rejects_different_originating_branch_without_transport() {
        let mut repo = repo();
        let mut transport = FakeTransport {
            receipt: Some(receipt()),
            ..FakeTransport::default()
        };
        let mut actor = actor();
        actor.branch_id = Some(RecordId::new("branch-2").unwrap());
        let error =
            verify_pos_pair_status(&mut repo, &mut transport, &actor, "pair-1", "cmd-0001", 400)
                .await
                .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn verify_rejects_different_originating_user_without_transport() {
        let mut repo = repo();
        let mut transport = FakeTransport {
            receipt: Some(receipt()),
            ..FakeTransport::default()
        };
        let mut actor = actor();
        actor.user_id = UserId::new("user-2").unwrap();
        let error =
            verify_pos_pair_status(&mut repo, &mut transport, &actor, "pair-1", "cmd-0001", 400)
                .await
                .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn verify_rejects_caller_without_branch_without_transport() {
        let mut repo = repo();
        let mut transport = FakeTransport {
            receipt: Some(receipt()),
            ..FakeTransport::default()
        };
        let mut actor = actor();
        actor.branch_id = None;
        let error =
            verify_pos_pair_status(&mut repo, &mut transport, &actor, "pair-1", "cmd-0001", 400)
                .await
                .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn verify_conflicted_when_peer_receipt_hash_mismatches() {
        let mut repo = repo();
        let mut drifted = receipt();
        drifted.payload_hash = "c".repeat(64);
        let mut transport = FakeTransport {
            receipt: Some(drifted),
            ..FakeTransport::default()
        };
        let status = verify_pos_pair_status(
            &mut repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap();
        assert_eq!(status.status, CommandStatus::Conflicted);
        assert!(status.receipt.is_some());
        assert!(transport.sent.is_empty());
        assert!(repo.receipts.is_empty());
    }
}
