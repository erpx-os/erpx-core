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
        command_payload_hash_targeted, transport_command_not_found, verify_pair_command,
        CommandCallerBinding, CommandIntent,
        CommandReceipt,
        CommandStatus, CommandTransportOutcome, FieldSharingError, InstallationPair,
        InstallationPairRepository, PairCommandRepository, PairCommandTransport, PgFieldSharing,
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
        if !self.modules.iter().any(|value| value == "pos") {
            return Err(scope_mismatch());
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
        || intent.grant_revision != pair.grant_revision
        || (intent.company_id != pair.initiator_company_id
            && intent.company_id != pair.peer_company_id)
    {
        return Err(pair_not_found());
    }
    if let Some(receipt) = receipt {
        if !receipt_matches_intent(intent, receipt) {
            return Err(pair_not_found());
        }
    }
    Ok(())
}

fn expected_hash(intent: &CommandIntent) -> Option<String> {
    command_payload_hash_targeted(
        &intent.pair_id,
        &intent.package_id,
        &intent.kind,
        &intent.purpose,
        &intent.fields,
        intent.target.as_ref(),
    )
    .ok()
}

fn receipt_matches_intent(intent: &CommandIntent, receipt: &CommandReceipt) -> bool {
    receipt.command_id == intent.command_id
        && receipt.pair_id == intent.pair_id
        && receipt.package_id == intent.package_id
        && receipt.kind == intent.kind
        && expected_hash(intent).is_some_and(|hash| receipt.payload_hash == hash)
}

fn scoped_receipt(
    intent: &CommandIntent,
    stored: Option<&CommandReceipt>,
) -> Option<CommandReceipt> {
    match stored {
        Some(receipt) if receipt_matches_intent(intent, receipt) => Some(receipt.clone()),
        _ => None,
    }
}

fn require_intent_identity(intent: &CommandIntent) -> Result<(), BusinessError> {
    if expected_hash(intent).as_deref() != Some(intent.payload_hash.as_str()) {
        return Err(scope_mismatch());
    }
    Ok(())
}

fn require_outcome_identity(
    intent: &CommandIntent,
    outcome: &CommandTransportOutcome,
) -> Result<(), BusinessError> {
    if outcome.command_id != intent.command_id || outcome.payload_hash != intent.payload_hash {
        return Err(scope_mismatch());
    }
    if expected_hash(intent).as_deref() != Some(outcome.payload_hash.as_str()) {
        return Err(scope_mismatch());
    }
    if let Some(receipt) = &outcome.receipt {
        if receipt.command_id != intent.command_id || receipt.pair_id != intent.pair_id {
            return Err(pair_not_found());
        }
    }
    Ok(())
}

fn intent_snapshot_matches(original: &CommandIntent, reloaded: &CommandIntent) -> bool {
    original.command_id == reloaded.command_id
        && original.pair_id == reloaded.pair_id
        && original.company_id == reloaded.company_id
        && original.package_id == reloaded.package_id
        && original.kind == reloaded.kind
        && original.purpose == reloaded.purpose
        && original.payload_hash == reloaded.payload_hash
        && original.grant_revision == reloaded.grant_revision
        && original.prepared_at == reloaded.prepared_at
        && (original.sent_at == reloaded.sent_at
            || (original.sent_at.is_none() && reloaded.sent_at.is_some()))
        && original.fields == reloaded.fields
        && original.target == reloaded.target
}

fn pair_snapshot_matches(original: &InstallationPair, reloaded: &InstallationPair) -> bool {
    original.id == reloaded.id
        && original.holding_id == reloaded.holding_id
        && original.company_id == reloaded.company_id
        && original.initiator_company_id == reloaded.initiator_company_id
        && original.peer_company_id == reloaded.peer_company_id
        && original.initiator_installation_id == reloaded.initiator_installation_id
        && original.peer_installation_id == reloaded.peer_installation_id
        && original.peer_fingerprint == reloaded.peer_fingerprint
        && original.agreement_ref == reloaded.agreement_ref
        && original.grant_revision == reloaded.grant_revision
        && original.state == reloaded.state
        && original.version == reloaded.version
        && original.initiator_person_id == reloaded.initiator_person_id
        && original.initiator_user_id == reloaded.initiator_user_id
        && original.peer_approver_person_id == reloaded.peer_approver_person_id
        && original.peer_approver_user_id == reloaded.peer_approver_user_id
        && original.proposed_at == reloaded.proposed_at
        && original.effective_at == reloaded.effective_at
        && original.expires_at == reloaded.expires_at
        && original.decided_at == reloaded.decided_at
        && original.terminal_at == reloaded.terminal_at
}

fn binding_snapshot_matches(
    original: &CommandCallerBinding,
    reloaded: &CommandCallerBinding,
) -> bool {
    original.command_id == reloaded.command_id
        && original.pair_id == reloaded.pair_id
        && original.company_id == reloaded.company_id
        && original.holding_id == reloaded.holding_id
        && original.branch_id == reloaded.branch_id
        && original.user_id == reloaded.user_id
        && original.submitted_at == reloaded.submitted_at
}

fn require_original_identity(
    original_intent: &CommandIntent,
    original_pair: &InstallationPair,
    original_binding: &CommandCallerBinding,
    reloaded_intent: &CommandIntent,
    reloaded_pair: &InstallationPair,
    reloaded_binding: &CommandCallerBinding,
) -> Result<(), BusinessError> {
    if !intent_snapshot_matches(original_intent, reloaded_intent) {
        return Err(scope_mismatch());
    }
    if !pair_snapshot_matches(original_pair, reloaded_pair) {
        return Err(pair_not_found());
    }
    if !binding_snapshot_matches(original_binding, reloaded_binding) {
        return Err(pair_not_found());
    }
    Ok(())
}

fn require_reloaded_access(
    actor: &PosPairVerifyActor,
    pair_id: &str,
    intent: &CommandIntent,
    pair: &InstallationPair,
    binding: &CommandCallerBinding,
    stored: Option<&CommandReceipt>,
    outcome: &CommandTransportOutcome,
) -> Result<(), BusinessError> {
    require_outcome_identity(intent, outcome)?;
    require_pair_status_access(actor, pair_id, intent, pair, binding, stored)
}

fn scoped_outcome(
    intent: &CommandIntent,
    outcome: &CommandTransportOutcome,
    stored: Option<&CommandReceipt>,
) -> CommandTransportOutcome {
    if let Some(receipt) = &outcome.receipt {
        let matched =
            receipt_matches_intent(intent, receipt) && outcome.status == receipt.status();
        if matched {
            return outcome.clone();
        }
        if let Some(receipt) = scoped_receipt(intent, stored)
            .filter(|receipt| receipt.status() == CommandStatus::Conflicted)
        {
            return CommandTransportOutcome {
                command_id: intent.command_id.clone(),
                status: receipt.status(),
                payload_hash: intent.payload_hash.clone(),
                receipt: Some(receipt),
                held: outcome.held.clone(),
            };
        }
        return CommandTransportOutcome {
            command_id: intent.command_id.clone(),
            status: CommandStatus::Conflicted,
            payload_hash: intent.payload_hash.clone(),
            receipt: None,
            held: outcome.held.clone(),
        };
    }
    match outcome.status {
        CommandStatus::NotYetSent
        | CommandStatus::AwaitingOutcome
        | CommandStatus::Conflicted => outcome.clone(),
        _ => CommandTransportOutcome {
            command_id: intent.command_id.clone(),
            status: CommandStatus::Conflicted,
            payload_hash: intent.payload_hash.clone(),
            receipt: None,
            held: outcome.held.clone(),
        },
    }
}

fn unknown_outcome(
    intent: &CommandIntent,
    stored: Option<&CommandReceipt>,
    error: &BusinessError,
) -> Option<CommandTransportOutcome> {
    if error.kind != FailureKind::Unavailable {
        return None;
    }
    let receipt = scoped_receipt(intent, stored);
    let status = receipt
        .as_ref()
        .map_or_else(|| intent.status_without_receipt(), CommandReceipt::status);
    Some(CommandTransportOutcome {
        command_id: intent.command_id.clone(),
        status,
        payload_hash: intent.payload_hash.clone(),
        receipt,
        held: Some(error.code.to_owned()),
    })
}

fn status_from_outcome(
    binding: &CommandCallerBinding,
    intent: &CommandIntent,
    outcome: CommandTransportOutcome,
    stored: Option<&CommandReceipt>,
    inbox: InboxSyncOutcome,
    now: i64,
) -> Result<PosPairStatus, BusinessError> {
    require_outcome_identity(intent, &outcome)?;
    if binding.command_id != intent.command_id
        || binding.pair_id != intent.pair_id
        || binding.company_id != intent.company_id
    {
        return Err(scope_mismatch());
    }
    let mut status = outcome.status;
    let receipt = match &outcome.receipt {
        Some(receipt) => {
            let matched =
                receipt_matches_intent(intent, receipt) && outcome.status == receipt.status();
            if matched {
                Some(receipt.clone())
            } else {
                status = CommandStatus::Conflicted;
                scoped_receipt(intent, stored)
                    .filter(|receipt| receipt.status() == CommandStatus::Conflicted)
            }
        }
        None => {
            if !matches!(
                status,
                CommandStatus::NotYetSent
                    | CommandStatus::AwaitingOutcome
                    | CommandStatus::Conflicted
            ) {
                status = CommandStatus::Conflicted;
            }
            None
        }
    };
    let checked_at = receipt
        .as_ref()
        .map_or(now, |receipt| receipt.checked_at);
    Ok(PosPairStatus {
        command_id: intent.command_id.clone(),
        pair_id: intent.pair_id.as_str().to_owned(),
        company_id: binding.company_id.clone(),
        branch_id: Some(binding.branch_id.clone()),
        holding_id: binding.holding_id.clone(),
        user_id: binding.user_id.clone(),
        status,
        payload_hash: intent.payload_hash.clone(),
        checked_at,
        receipt,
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
    require_intent_identity(&intent)?;
    let original_intent = intent.clone();
    let original_pair = pair.clone();
    let original_binding = binding.clone();
    let outcome = match verify_pair_command(repository, transport, command_id, now).await {
        Ok(outcome) => outcome,
        Err(error) => {
            let error = business(error);
            match unknown_outcome(&intent, receipt.as_ref(), &error) {
                Some(outcome) => outcome,
                None => return Err(error),
            }
        }
    };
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
    let binding = repository
        .load_command_caller_binding(command_id)
        .await
        .map_err(business)?
        .ok_or_else(pair_not_found)?;
    let stored = repository
        .load_command_receipt(command_id)
        .await
        .map_err(business)?;
    require_original_identity(
        &original_intent,
        &original_pair,
        &original_binding,
        &intent,
        &pair,
        &binding,
    )?;
    require_reloaded_access(
        actor,
        pair_id,
        &intent,
        &pair,
        &binding,
        stored.as_ref(),
        &outcome,
    )?;
    status_from_outcome(
        &binding,
        &intent,
        outcome,
        stored.as_ref(),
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
        require_intent_identity(&intent)?;
        let original_intent = intent.clone();
        let original_pair = pair.clone();
        let original_binding = binding.clone();
        let verified = self
            .bridge
            .backend()
            .verify_pair_command(pair_id, command_id, now)
            .await;
        let outcome = match verified {
            Ok(outcome) => outcome,
            Err(error) => match unknown_outcome(&intent, receipt.as_ref(), &error) {
                Some(outcome) => outcome,
                None => return Err(error),
            },
        };
        let (intent, pair, stored, binding) = load_status_facts(&pool, command_id).await?;
        let intent = intent.ok_or_else(transport_command_not_found)?;
        let pair = pair.ok_or_else(pair_not_found)?;
        let binding = binding.ok_or_else(pair_not_found)?;
        require_original_identity(
            &original_intent,
            &original_pair,
            &original_binding,
            &intent,
            &pair,
            &binding,
        )?;
        require_reloaded_access(
            actor,
            pair_id,
            &intent,
            &pair,
            &binding,
            stored.as_ref(),
            &outcome,
        )?;
        let sync_outcome = scoped_outcome(&intent, &outcome, stored.as_ref());
        let inbox =
            crate::pair_pos_inbox::sync_status(pool.clone(), &sync_outcome, actor, &binding, now)
                .await;
        status_from_outcome(&binding, &intent, outcome, stored.as_ref(), inbox, now)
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
        CommandEnvelope, CommandStatus, CommandTarget, FieldAccessGrant, FieldClass,
        FieldRevocationTombstone,
        FieldSharingKey, FieldSharingPolicy, InstallationId, PairAppGrant, PairFuture, PairState,
        ProjectedField, PublicationRegistry, ReceiptOutcome, SharingDisposition, TransportReply,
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
            field_class: Some(FieldClass::Normal),
            fresh_until: Some(i64::MAX / 2),
        }
    }

    fn amount_hash(amount: i64) -> String {
        command_payload_hash_targeted(
            &RecordId::new("pair-1").unwrap(),
            "pos",
            "charge_to_room",
            "charge",
            &[ProjectedField {
                key: key(),
                value: amount,
                masked: false,
            }],
            None,
        )
        .unwrap()
    }

    fn stay_target(stay_id: &str) -> CommandTarget {
        CommandTarget {
            property_id: "property-1".to_owned(),
            account_id: "account-1".to_owned(),
            stay_id: stay_id.to_owned(),
        }
    }

    fn stay_hash(amount: i64, stay_id: &str) -> String {
        command_payload_hash_targeted(
            &RecordId::new("pair-1").unwrap(),
            "pos",
            "charge_to_room",
            "charge",
            &[ProjectedField {
                key: key(),
                value: amount,
                masked: false,
            }],
            Some(&stay_target(stay_id)),
        )
        .unwrap()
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
            payload_hash: amount_hash(1500),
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
            payload_hash: amount_hash(1500),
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

    #[derive(Clone, Default)]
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
    async fn verify_unclassified_field_is_held_not_shareable() {
        let mut repo = repo();
        repo.policies[0].field_class = None;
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
        assert_eq!(
            status.held.as_deref(),
            Some("FIELD_SHARING_NOT_SHAREABLE")
        );
        assert_eq!(repo.receipts.len(), 1);
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert_eq!(
            status_json(&status)["held"],
            "FIELD_SHARING_NOT_SHAREABLE"
        );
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
    async fn verify_rejects_actor_without_pos_module_without_transport() {
        let mut repo = repo();
        let mut transport = FakeTransport {
            receipt: Some(receipt()),
            ..FakeTransport::default()
        };
        let mut actor = actor();
        actor.modules = vec!["finance".to_owned()];
        let error =
            verify_pos_pair_status(&mut repo, &mut transport, &actor, "pair-1", "cmd-0001", 400)
                .await
                .unwrap_err();
        assert_eq!(error.code, "PAIR_VERIFY_SCOPE_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
        assert!(repo.receipts.is_empty());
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
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Conflicted);
        assert_eq!(repo.receipts[0].pair_id.as_str(), "pair-1");
        assert_eq!(repo.receipts[0].payload_hash, amount_hash(1500));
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
        let receipt = status.receipt.as_ref().unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Conflicted);
        assert_eq!(receipt.payload_hash, amount_hash(1500));
        assert_eq!(receipt.package_id, "pos");
        assert_eq!(receipt.kind, "charge_to_room");
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Conflicted);
        assert_eq!(repo.receipts[0].payload_hash, amount_hash(1500));
    }

    #[tokio::test]
    async fn verify_rejects_stored_receipt_replayed_for_other_payload() {
        let mut repo = repo();
        let mut stored = receipt();
        stored.payload_hash = "c".repeat(64);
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
        assert_eq!(error.kind, FailureKind::NotFound);
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn verify_rejects_intent_from_other_agreement_without_transport() {
        let mut repo = repo();
        repo.intents[0].grant_revision = "b".repeat(64);
        repo.receipts = vec![receipt()];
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
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn verify_conflicting_recovered_receipt_not_accepted() {
        let mut repo = repo();
        let mut foreign = receipt();
        foreign.package_id = "other".to_owned();
        let mut transport = FakeTransport {
            receipt: Some(foreign),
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
        let receipt = status.receipt.as_ref().unwrap();
        assert_eq!(receipt.package_id, "pos");
        assert_eq!(receipt.outcome, ReceiptOutcome::Conflicted);
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Conflicted);
        assert_eq!(repo.receipts[0].package_id, "pos");
    }

    #[tokio::test]
    async fn verify_rejects_peer_receipt_for_other_command_without_leak() {
        let mut repo = repo();
        let mut foreign = receipt();
        foreign.command_id = "cmd-9999".to_owned();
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
        assert_eq!(error.kind, FailureKind::NotFound);
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].command_id, "cmd-0001");
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Conflicted);
    }

    #[tokio::test]
    async fn verify_conflicted_when_peer_receipt_kind_mismatches() {
        let mut repo = repo();
        let mut drifted = receipt();
        drifted.kind = "other_kind".to_owned();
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
        let receipt = status.receipt.as_ref().unwrap();
        assert_eq!(receipt.kind, "charge_to_room");
        assert_eq!(receipt.outcome, ReceiptOutcome::Conflicted);
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].kind, "charge_to_room");
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Conflicted);
    }

    #[tokio::test]
    async fn verify_rejects_stored_receipt_with_wrong_kind_without_transport() {
        let mut repo = repo();
        let mut stored = receipt();
        stored.kind = "other_kind".to_owned();
        repo.receipts = vec![stored];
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
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn verify_rejects_binding_for_other_command_without_transport() {
        let mut repo = repo();
        repo.bindings[0].command_id = "cmd-9999".to_owned();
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
    async fn verify_conflicted_when_peer_receipt_amount_mismatches() {
        let mut repo = repo();
        let mut drifted = receipt();
        drifted.payload_hash = amount_hash(9999);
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
        let receipt = status.receipt.as_ref().unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Conflicted);
        assert_eq!(receipt.payload_hash, amount_hash(1500));
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Conflicted);
        assert_eq!(repo.receipts[0].payload_hash, amount_hash(1500));
    }

    #[tokio::test]
    async fn verify_rejects_drifted_intent_hash_before_settling_other_amount() {
        let mut repo = repo();
        repo.intents[0].payload_hash = amount_hash(9999);
        let mut drifted = receipt();
        drifted.payload_hash = amount_hash(9999);
        let mut transport = FakeTransport {
            receipt: Some(drifted),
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
        assert_eq!(error.code, "PAIR_VERIFY_SCOPE_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn verify_rejects_intent_company_outside_pair_without_transport() {
        let mut repo = repo();
        repo.pair.as_mut().unwrap().initiator_company_id =
            CompanyId::new("company-1").unwrap();
        repo.pair.as_mut().unwrap().peer_company_id = CompanyId::new("company-2").unwrap();
        repo.pair.as_mut().unwrap().company_id = CompanyId::new("company-3").unwrap();
        repo.intents[0].company_id = CompanyId::new("company-3").unwrap();
        repo.bindings[0].company_id = CompanyId::new("company-3").unwrap();
        let mut transport = FakeTransport {
            receipt: Some(receipt()),
            ..FakeTransport::default()
        };
        let mut actor = actor();
        actor.company_id = CompanyId::new("company-3").unwrap();
        actor.assignment_company_id = CompanyId::new("company-3").unwrap();
        let error =
            verify_pos_pair_status(&mut repo, &mut transport, &actor, "pair-1", "cmd-0001", 400)
                .await
                .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[test]
    fn reloaded_drifted_intent_hash_is_scope_mismatch() {
        let mut drifted_intent = intent();
        drifted_intent.payload_hash = amount_hash(9999);
        let mut stored = receipt();
        stored.payload_hash = amount_hash(9999);
        let outcome = CommandTransportOutcome {
            command_id: "cmd-0001".to_owned(),
            status: CommandStatus::Confirmed,
            payload_hash: amount_hash(9999),
            receipt: Some(stored.clone()),
            held: None,
        };
        let error = require_reloaded_access(
            &actor(),
            "pair-1",
            &drifted_intent,
            &pair(),
            &binding(),
            Some(&stored),
            &outcome,
        )
        .unwrap_err();
        assert_eq!(error.code, "PAIR_VERIFY_SCOPE_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn reloaded_foreign_receipt_is_not_found() {
        let mut foreign = receipt();
        foreign.pair_id = RecordId::new("pair-2").unwrap();
        let outcome = CommandTransportOutcome {
            command_id: "cmd-0001".to_owned(),
            status: CommandStatus::Confirmed,
            payload_hash: amount_hash(1500),
            receipt: Some(foreign),
            held: None,
        };
        let error = require_reloaded_access(
            &actor(),
            "pair-1",
            &intent(),
            &pair(),
            &binding(),
            None,
            &outcome,
        )
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
    }

    #[test]
    fn reloaded_sound_intent_with_unrelated_stored_receipt_is_not_found() {
        let mut stored = receipt();
        stored.payload_hash = "c".repeat(64);
        let outcome = CommandTransportOutcome {
            command_id: "cmd-0001".to_owned(),
            status: CommandStatus::Confirmed,
            payload_hash: amount_hash(1500),
            receipt: Some(receipt()),
            held: None,
        };
        let error = require_reloaded_access(
            &actor(),
            "pair-1",
            &intent(),
            &pair(),
            &binding(),
            Some(&stored),
            &outcome,
        )
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
    }

    struct SharedRepo(std::sync::Arc<std::sync::Mutex<FakeRepo>>);

    impl PairCommandRepository for SharedRepo {
        type Error = FieldSharingError;

        fn load_pair<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
            let shared = self.0.clone();
            let pair_id = pair_id.to_owned();
            Box::pin(async move {
                Ok(shared
                    .lock()
                    .unwrap()
                    .pair
                    .clone()
                    .filter(|row| row.id.as_str() == pair_id))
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
            let shared = self.0.clone();
            Box::pin(async move { Ok(shared.lock().unwrap().policies.clone()) })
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
            let shared = self.0.clone();
            let command_id = command_id.to_owned();
            Box::pin(async move {
                Ok(shared
                    .lock()
                    .unwrap()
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
            let shared = self.0.clone();
            let intent = intent.clone();
            Box::pin(async move {
                let mut repo = shared.lock().unwrap();
                match repo
                    .intents
                    .iter_mut()
                    .find(|row| row.command_id == intent.command_id)
                {
                    Some(row) => *row = intent,
                    None => repo.intents.push(intent),
                }
                Ok(())
            })
        }

        fn load_command_caller_binding<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandCallerBinding>, Self::Error> {
            let shared = self.0.clone();
            let command_id = command_id.to_owned();
            Box::pin(async move {
                Ok(shared
                    .lock()
                    .unwrap()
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
            let shared = self.0.clone();
            let command_id = command_id.to_owned();
            Box::pin(async move {
                Ok(shared
                    .lock()
                    .unwrap()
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
            let shared = self.0.clone();
            let receipt = receipt.clone();
            Box::pin(async move {
                let mut repo = shared.lock().unwrap();
                if !repo
                    .receipts
                    .iter()
                    .any(|row| row.command_id == receipt.command_id)
                {
                    repo.receipts.push(receipt);
                }
                Ok(())
            })
        }
    }

    struct MutatingTransport {
        shared: std::sync::Arc<std::sync::Mutex<FakeRepo>>,
        receipt: Option<CommandReceipt>,
        sent: Vec<CommandEnvelope>,
        swapped: bool,
    }

    impl PairCommandTransport for MutatingTransport {
        type Error = FieldSharingError;

        fn send<'a>(
            &'a mut self,
            envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            Box::pin(async move {
                self.sent.push(envelope.clone());
                Ok(TransportReply::Unknown)
            })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            _command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                if !self.swapped {
                    self.swapped = true;
                    self.shared.lock().unwrap().bindings[0].branch_id =
                        RecordId::new("branch-2").unwrap();
                }
                Ok(self.receipt.clone())
            })
        }
    }

    #[tokio::test]
    async fn verify_rejects_binding_swapped_during_transport() {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(repo()));
        let mut shared_repo = SharedRepo(shared.clone());
        let mut transport = MutatingTransport {
            shared,
            receipt: Some(receipt()),
            sent: Vec::new(),
            swapped: false,
        };
        let error = verify_pos_pair_status(
            &mut shared_repo,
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
    }

    #[tokio::test]
    async fn verify_repeat_confirms_once_and_unknown_never_sends() {
        let mut repo1 = repo();
        let mut transport = FakeTransport {
            receipt: Some(receipt()),
            ..FakeTransport::default()
        };
        let first = verify_pos_pair_status(
            &mut repo1,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap();
        let second = verify_pos_pair_status(
            &mut repo1,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            500,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.checked_at, 400);
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert_eq!(repo1.receipts.len(), 1);
        assert!(transport.sent.is_empty());

        let mut repo2 = repo();
        let mut transport = FakeTransport::default();
        for now in [400, 500] {
            let status = verify_pos_pair_status(
                &mut repo2,
                &mut transport,
                &actor(),
                "pair-1",
                "cmd-0001",
                now,
            )
            .await
            .unwrap();
            assert_eq!(status.status, CommandStatus::AwaitingOutcome);
            assert!(status.receipt.is_none());
        }
        assert_eq!(
            transport.lookups,
            vec!["cmd-0001".to_owned(), "cmd-0001".to_owned()]
        );
        assert!(transport.sent.is_empty());
        assert!(repo2.receipts.is_empty());
    }

    #[test]
    fn scoped_outcome_rejects_terminal_remote_status_without_receipt() {
        let outcome = CommandTransportOutcome {
            command_id: "cmd-0001".to_owned(),
            status: CommandStatus::Confirmed,
            payload_hash: amount_hash(1500),
            receipt: None,
            held: Some("PAIR_COMMAND_INVALID".to_owned()),
        };
        let scoped = scoped_outcome(&intent(), &outcome, None);
        assert_eq!(scoped.command_id, "cmd-0001");
        assert_eq!(scoped.status, CommandStatus::Conflicted);
        assert_eq!(scoped.payload_hash, amount_hash(1500));
        assert!(scoped.receipt.is_none());
        assert_eq!(scoped.held.as_deref(), Some("PAIR_COMMAND_INVALID"));
    }

    #[test]
    fn status_from_outcome_rejects_receiptless_confirmed_remote_status() {
        let outcome = CommandTransportOutcome {
            command_id: "cmd-0001".to_owned(),
            status: CommandStatus::Confirmed,
            payload_hash: amount_hash(1500),
            receipt: None,
            held: None,
        };
        let status = status_from_outcome(
            &binding(),
            &intent(),
            outcome,
            None,
            InboxSyncOutcome::not_attempted("cmd-0001"),
            400,
        )
        .unwrap();
        assert_eq!(status.status, CommandStatus::Conflicted);
        assert!(status.receipt.is_none());
        assert_eq!(status.payload_hash, amount_hash(1500));
        assert_eq!(status.checked_at, 400);
    }

    #[test]
    fn scoped_outcome_passes_receiptless_awaiting_remote_status() {
        let outcome = CommandTransportOutcome {
            command_id: "cmd-0001".to_owned(),
            status: CommandStatus::AwaitingOutcome,
            payload_hash: amount_hash(1500),
            receipt: None,
            held: None,
        };
        assert_eq!(scoped_outcome(&intent(), &outcome, None), outcome);
    }

    struct ForeignReceiptTransport {
        shared: std::sync::Arc<std::sync::Mutex<FakeRepo>>,
        foreign: Option<CommandReceipt>,
        sent: Vec<CommandEnvelope>,
        swapped: bool,
    }

    impl PairCommandTransport for ForeignReceiptTransport {
        type Error = FieldSharingError;

        fn send<'a>(
            &'a mut self,
            envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            Box::pin(async move {
                self.sent.push(envelope.clone());
                Ok(TransportReply::Unknown)
            })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            _command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                if !self.swapped {
                    self.swapped = true;
                    self.shared.lock().unwrap().receipts.push(receipt());
                }
                Ok(self.foreign.clone())
            })
        }
    }

    #[tokio::test]
    async fn verify_mismatched_remote_receipt_cannot_complete_different_charge() {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(repo()));
        let mut shared_repo = SharedRepo(shared.clone());
        let mut foreign = receipt();
        foreign.payload_hash = amount_hash(9999);
        let mut transport = ForeignReceiptTransport {
            shared,
            foreign: Some(foreign),
            sent: Vec::new(),
            swapped: false,
        };
        let status = verify_pos_pair_status(
            &mut shared_repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap();
        assert_eq!(status.status, CommandStatus::Conflicted);
        assert!(status.receipt.is_none());
        assert!(transport.sent.is_empty());
    }

    #[test]
    fn scoped_outcome_mismatched_remote_receipt_cannot_complete_different_charge() {
        let mut foreign = receipt();
        foreign.payload_hash = amount_hash(9999);
        let outcome = CommandTransportOutcome {
            command_id: "cmd-0001".to_owned(),
            status: CommandStatus::Confirmed,
            payload_hash: amount_hash(1500),
            receipt: Some(foreign),
            held: Some("PAIR_COMMAND_INVALID".to_owned()),
        };
        let scoped = scoped_outcome(&intent(), &outcome, Some(&receipt()));
        assert_eq!(scoped.status, CommandStatus::Conflicted);
        assert_eq!(scoped.payload_hash, amount_hash(1500));
        assert!(scoped.receipt.is_none());
        assert_eq!(scoped.held.as_deref(), Some("PAIR_COMMAND_INVALID"));
    }

    struct PairSwapTransport {
        shared: std::sync::Arc<std::sync::Mutex<FakeRepo>>,
        receipt: Option<CommandReceipt>,
        sent: Vec<CommandEnvelope>,
        swapped: bool,
    }

    impl PairCommandTransport for PairSwapTransport {
        type Error = FieldSharingError;

        fn send<'a>(
            &'a mut self,
            envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            Box::pin(async move {
                self.sent.push(envelope.clone());
                Ok(TransportReply::Unknown)
            })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            _command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                if !self.swapped {
                    self.swapped = true;
                    let mut guard = self.shared.lock().unwrap();
                    let pair = guard.pair.as_mut().unwrap();
                    pair.peer_installation_id = InstallationId::new("install-x").unwrap();
                    pair.peer_fingerprint = "d".repeat(64);
                }
                Ok(self.receipt.clone())
            })
        }
    }

    #[tokio::test]
    async fn verify_rejects_pair_installation_swapped_during_lookup() {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(repo()));
        let mut shared_repo = SharedRepo(shared.clone());
        let mut transport = PairSwapTransport {
            shared,
            receipt: Some(receipt()),
            sent: Vec::new(),
            swapped: false,
        };
        let error = verify_pos_pair_status(
            &mut shared_repo,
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
    }

    struct RevokeSwapTransport {
        shared: std::sync::Arc<std::sync::Mutex<FakeRepo>>,
        receipt: Option<CommandReceipt>,
        sent: Vec<CommandEnvelope>,
        swapped: bool,
    }

    impl PairCommandTransport for RevokeSwapTransport {
        type Error = FieldSharingError;

        fn send<'a>(
            &'a mut self,
            envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            Box::pin(async move {
                self.sent.push(envelope.clone());
                Ok(TransportReply::Unknown)
            })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            _command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                if !self.swapped {
                    self.swapped = true;
                    let mut guard = self.shared.lock().unwrap();
                    let pair = guard.pair.as_mut().unwrap();
                    pair.state = PairState::Revoked;
                    pair.version += 1;
                    pair.terminal_at = Some(350);
                }
                Ok(self.receipt.clone())
            })
        }
    }

    #[tokio::test]
    async fn verify_rejects_pair_revoked_during_lookup() {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(repo()));
        let mut shared_repo = SharedRepo(shared.clone());
        let mut transport = RevokeSwapTransport {
            shared,
            receipt: Some(receipt()),
            sent: Vec::new(),
            swapped: false,
        };
        let error = verify_pos_pair_status(
            &mut shared_repo,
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
    }

    struct IntentSwapTransport {
        shared: std::sync::Arc<std::sync::Mutex<FakeRepo>>,
        receipt: Option<CommandReceipt>,
        sent: Vec<CommandEnvelope>,
        swapped: bool,
    }

    impl PairCommandTransport for IntentSwapTransport {
        type Error = FieldSharingError;

        fn send<'a>(
            &'a mut self,
            envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            Box::pin(async move {
                self.sent.push(envelope.clone());
                Ok(TransportReply::Unknown)
            })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            _command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                if !self.swapped {
                    self.swapped = true;
                    let intent = &mut self.shared.lock().unwrap().intents[0];
                    intent.fields[0].value = 9999;
                    intent.payload_hash = amount_hash(9999);
                }
                Ok(self.receipt.clone())
            })
        }
    }

    #[tokio::test]
    async fn verify_rejects_intent_amount_swapped_during_lookup() {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(repo()));
        let mut shared_repo = SharedRepo(shared.clone());
        let mut transport = IntentSwapTransport {
            shared,
            receipt: Some(receipt()),
            sent: Vec::new(),
            swapped: false,
        };
        let error = verify_pos_pair_status(
            &mut shared_repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAIR_VERIFY_SCOPE_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(transport.sent.is_empty());
    }

    struct BindingSwapTransport {
        shared: std::sync::Arc<std::sync::Mutex<FakeRepo>>,
        receipt: Option<CommandReceipt>,
        sent: Vec<CommandEnvelope>,
        swapped: bool,
    }

    impl PairCommandTransport for BindingSwapTransport {
        type Error = FieldSharingError;

        fn send<'a>(
            &'a mut self,
            envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            Box::pin(async move {
                self.sent.push(envelope.clone());
                Ok(TransportReply::Unknown)
            })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            _command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                if !self.swapped {
                    self.swapped = true;
                    self.shared.lock().unwrap().bindings[0].submitted_at = 201;
                }
                Ok(self.receipt.clone())
            })
        }
    }

    #[tokio::test]
    async fn verify_rejects_binding_submitted_at_swapped_during_lookup() {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(repo()));
        let mut shared_repo = SharedRepo(shared.clone());
        let mut transport = BindingSwapTransport {
            shared,
            receipt: Some(receipt()),
            sent: Vec::new(),
            swapped: false,
        };
        let error = verify_pos_pair_status(
            &mut shared_repo,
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
    }

    struct SentSwapTransport {
        shared: std::sync::Arc<std::sync::Mutex<FakeRepo>>,
        receipt: Option<CommandReceipt>,
        sent: Vec<CommandEnvelope>,
        swapped: bool,
        sent_at: Option<i64>,
    }

    impl PairCommandTransport for SentSwapTransport {
        type Error = FieldSharingError;

        fn send<'a>(
            &'a mut self,
            envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            Box::pin(async move {
                self.sent.push(envelope.clone());
                Ok(TransportReply::Unknown)
            })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            _command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                if !self.swapped {
                    self.swapped = true;
                    let sent_at = self.sent_at;
                    self.shared.lock().unwrap().intents[0].sent_at = sent_at;
                }
                Ok(self.receipt.clone())
            })
        }
    }

    #[tokio::test]
    async fn verify_rejects_intent_sent_at_swapped_during_lookup() {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(repo()));
        let mut shared_repo = SharedRepo(shared.clone());
        let mut transport = SentSwapTransport {
            shared,
            receipt: Some(receipt()),
            sent: Vec::new(),
            swapped: false,
            sent_at: None,
        };
        let error = verify_pos_pair_status(
            &mut shared_repo,
            &mut transport,
            &actor(),
            "pair-1",
            "cmd-0001",
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAIR_VERIFY_SCOPE_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(transport.sent.is_empty());
    }

    #[tokio::test]
    async fn verify_allows_intent_sent_at_progression_during_lookup() {
        let mut base = repo();
        base.intents[0].sent_at = None;
        let shared = std::sync::Arc::new(std::sync::Mutex::new(base));
        let mut shared_repo = SharedRepo(shared.clone());
        let mut transport = SentSwapTransport {
            shared,
            receipt: None,
            sent: Vec::new(),
            swapped: false,
            sent_at: Some(201),
        };
        let status = verify_pos_pair_status(
            &mut shared_repo,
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
    }

    #[tokio::test]
    async fn verify_conflicted_when_peer_receipt_guest_stay_mismatches() {
        let mut repo = repo();
        repo.intents[0].target = Some(stay_target("stay-1"));
        repo.intents[0].payload_hash = stay_hash(1500, "stay-1");
        let mut drifted = receipt();
        drifted.payload_hash = stay_hash(1500, "stay-2");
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
        let receipt = status.receipt.as_ref().unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Conflicted);
        assert_eq!(receipt.payload_hash, stay_hash(1500, "stay-1"));
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Conflicted);
        assert_eq!(repo.receipts[0].payload_hash, stay_hash(1500, "stay-1"));
    }

    #[tokio::test]
    async fn verify_rejects_peer_receipt_for_other_currency_command() {
        let thb = format!("pos-room-charge-{}", "a".repeat(64));
        let usd = format!("pos-room-charge-{}", "b".repeat(64));
        let mut repo = repo();
        repo.intents[0].command_id = thb.clone();
        repo.bindings[0].command_id = thb.clone();
        let mut foreign = receipt();
        foreign.command_id = usd;
        let mut transport = FakeTransport {
            receipt: Some(foreign),
            ..FakeTransport::default()
        };
        let error = verify_pos_pair_status(
            &mut repo,
            &mut transport,
            &actor(),
            "pair-1",
            &thb,
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert!(transport.sent.is_empty());
        assert_eq!(transport.lookups, vec![thb.clone()]);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].command_id, thb);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Conflicted);
    }

    #[test]
    fn unknown_outcome_only_for_unavailable_errors() {
        let outcome = unknown_outcome(&intent(), None, &business_error()).unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(outcome.receipt.is_none());
        assert_eq!(outcome.held.as_deref(), Some("PAIR_TRANSPORT_UNAVAILABLE"));
        assert_eq!(outcome.payload_hash, amount_hash(1500));
        assert!(unknown_outcome(&intent(), None, &scope_mismatch()).is_none());
        let stored = unknown_outcome(&intent(), Some(&receipt()), &business_error()).unwrap();
        assert_eq!(stored.status, CommandStatus::Confirmed);
        assert_eq!(stored.receipt.as_ref().unwrap().payload_hash, amount_hash(1500));
    }

    struct FlakyRepo {
        inner: FakeRepo,
        receipt_loads: usize,
        fail_receipt_load: usize,
    }

    impl PairCommandRepository for FlakyRepo {
        type Error = FieldSharingError;

        fn load_pair<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
            Box::pin(async move { self.inner.load_pair(pair_id).await })
        }

        fn load_app_grants<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Vec<PairAppGrant>, Self::Error> {
            Box::pin(async move { self.inner.load_app_grants(pair_id).await })
        }

        fn load_policies<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
            Box::pin(async move { self.inner.load_policies(pair_id).await })
        }

        fn load_publication_registry<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Option<PublicationRegistry>, Self::Error> {
            Box::pin(async move { self.inner.load_publication_registry(pair_id).await })
        }

        fn load_field_access<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldAccessGrant>, Self::Error> {
            Box::pin(async move { self.inner.load_field_access(pair_id).await })
        }

        fn load_revocation_tombstones<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
            Box::pin(async move { self.inner.load_revocation_tombstones(pair_id).await })
        }

        fn load_command_intent<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandIntent>, Self::Error> {
            Box::pin(async move { self.inner.load_command_intent(command_id).await })
        }

        fn save_command_intent<'a>(
            &'a mut self,
            intent: &'a CommandIntent,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move { self.inner.save_command_intent(intent).await })
        }

        fn load_command_caller_binding<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandCallerBinding>, Self::Error> {
            Box::pin(async move { self.inner.load_command_caller_binding(command_id).await })
        }

        fn load_command_receipt<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                self.receipt_loads += 1;
                if self.receipt_loads == self.fail_receipt_load {
                    return Err(business_error().into());
                }
                self.inner.load_command_receipt(command_id).await
            })
        }

        fn save_command_receipt<'a>(
            &'a mut self,
            receipt: &'a CommandReceipt,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move { self.inner.save_command_receipt(receipt).await })
        }
    }

    #[tokio::test]
    async fn verify_unavailable_during_verify_is_awaiting_unknown() {
        let mut repo = FlakyRepo {
            inner: repo(),
            receipt_loads: 0,
            fail_receipt_load: 2,
        };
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
        assert!(status.receipt.is_none());
        assert_eq!(
            status.held.as_deref(),
            Some("PAIR_TRANSPORT_UNAVAILABLE")
        );
        assert_eq!(status.checked_at, 400);
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
        assert!(repo.inner.receipts.is_empty());
    }

    #[tokio::test]
    async fn verify_unavailable_during_verify_keeps_stored_confirmation() {
        let mut inner = repo();
        inner.receipts = vec![receipt()];
        let mut repo = FlakyRepo {
            inner,
            receipt_loads: 0,
            fail_receipt_load: 2,
        };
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
        assert_eq!(
            status.receipt.as_ref().unwrap().payload_hash,
            amount_hash(1500)
        );
        assert_eq!(
            status.held.as_deref(),
            Some("PAIR_TRANSPORT_UNAVAILABLE")
        );
        assert!(transport.sent.is_empty());
        assert!(transport.lookups.is_empty());
    }
}
