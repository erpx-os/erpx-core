//! Native PMS day-close command orchestration.
//!
//! The repository owns only PMS rows under the caller's serializable unit.
//! The day-control counts, Finance chart/account answers and — once it exists —
//! the room-night posting consumer are public ports supplied by composition.
//! This use case never mints an actor, a Company, a permission, a Finance
//! balance or a folio charge.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::night_audit::{
    MAX_STAYS, NIGHT_POSTING_BATCH, PmsNightAuditActor, PmsNightAuditCommand, PmsNightAuditFacts,
    PmsNightAuditGuard, PmsNightAuditOperation, PmsNightAuditPlan, PmsNightAuditResult,
    PmsNightCharge, PmsNightDayControlFacts, PmsNightSetupFacts, PmsNightSetupScope, invalid,
    outstanding_night_count, plan_night_audit, posted_night_entries_cover, posting_invalid,
    posting_port_required, required_night_charges,
};
use crate::domain::room_board::PmsRecord;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sha2::{Digest, Sha256};

/// Cross-owner day-close guard. POS, Finance and Inventory own these counts;
/// the PMS command only decides whether each count blocks the close.
#[derive(Clone, Debug)]
pub struct PmsNightControlScope {
    pub company_id: String,
    pub branch_id: String,
    pub property_id: String,
    pub business_date: String,
}

pub trait PmsNightAuditGuardPort {
    type Error: Send;
    /// Retained `hospitalityDayControls` counts for this hotel business date.
    fn day_controls<'a>(
        &'a mut self,
        scope: &'a PmsNightControlScope,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsNightDayControlFacts, Self::Error>;
    /// Retained `validSetup`: the configured chart and control accounts still
    /// exist as the retained categories in the same company chart/currency.
    fn setup<'a>(
        &'a mut self,
        scope: &'a PmsNightSetupScope,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsNightSetupFacts, Self::Error>;
}

#[derive(Clone, Debug)]
pub struct PmsNightPostingScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub property_id: String,
    pub business_date: String,
    pub actor_id: String,
}

pub trait PmsNightPostingPort: Send {
    type Error: Send;
    fn post_room_nights<'a>(
        &'a mut self,
        scope: &'a PmsNightPostingScope,
        key: &'a CommandKey,
        charges: &'a [PmsNightCharge],
        now: i64,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error>;
}

#[derive(Clone, Debug, Default)]
pub struct PmsNightPostingUnbound;

impl PmsNightPostingPort for PmsNightPostingUnbound {
    type Error = BusinessError;

    fn post_room_nights<'a>(
        &'a mut self,
        _scope: &'a PmsNightPostingScope,
        _key: &'a CommandKey,
        _charges: &'a [PmsNightCharge],
        _now: i64,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        Box::pin(async move { Err(posting_port_required()) })
    }
}

pub trait PmsNightAuditRepository: Send {
    type Error: From<BusinessError> + Send;
    /// Replay one committed receipt for this exact command key. A mismatched
    /// request hash is an idempotency conflict, never a second write.
    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsNightAuditCommand,
    ) -> PmsBoardFuture<'a, Option<PmsNightAuditResult>, Self::Error>;
    /// Lock the property row and load every owner fact this command needs.
    fn load<'a>(
        &'a mut self,
        actor: &'a PmsNightAuditActor,
        command: &'a PmsNightAuditCommand,
    ) -> PmsBoardFuture<'a, PmsNightAuditFacts, Self::Error>;
    /// Persist the planned rows, property version, job, receipt, audit and
    /// outbox together in the caller's serializable transaction.
    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsNightAuditActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsNightAuditPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsNightAuditResult, Self::Error>;
    fn post_room_nights<'a>(
        &'a mut self,
        _scope: &'a PmsNightPostingScope,
        _key: &'a CommandKey,
        _charges: &'a [PmsNightCharge],
        _now: i64,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        Box::pin(async move { Err(posting_port_required().into()) })
    }
}

fn replay_shape_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "The retained result is unavailable.",
    )
}

/// Execute one retained `night.start`/`night.resume` as one idempotent owner
/// command. The worker-only `night.step` has its own entry point.
pub async fn pms_night_audit<R, G>(
    actor: &PmsNightAuditActor,
    key: &CommandKey,
    command: &PmsNightAuditCommand,
    repository: &mut R,
    guard: &mut G,
    now: i64,
) -> Result<PmsNightAuditResult, R::Error>
where
    R: PmsNightAuditRepository,
    G: PmsNightAuditGuardPort,
    R::Error: From<G::Error>,
{
    if command.worker {
        return Err(invalid().into());
    }
    // The retained user entry point rejects `night.step` with 403
    // `PMS_WORKER_ONLY` before the receipt or the property lock.
    actor.require_command(command.operation(), false, now)?;
    command.validate()?;
    let request_hash = night_audit_request_hash(actor, command)?;
    if let Some(result) = repository.replay(key, &request_hash, command).await? {
        if !fits_replay(command, &result) {
            return Err(replay_shape_invalid().into());
        }
        return Ok(result);
    }
    let facts = repository.load(actor, command).await?;
    require_scope(actor, command, &facts)?;
    // Retained `night.start` reads the cross-owner day-control report; a resume
    // keeps the stored blockers and only revalidates the Finance setup.
    let controls = if command.operation() == PmsNightAuditOperation::Start {
        guard
            .day_controls(
                &PmsNightControlScope {
                    company_id: facts.property.company_id.clone(),
                    branch_id: facts.property.branch_id.clone(),
                    property_id: facts.property.id.clone(),
                    business_date: facts.property.business_date.clone(),
                },
                now,
            )
            .await
            .map_err(R::Error::from)?
    } else {
        PmsNightDayControlFacts::default()
    };
    let scope = PmsNightSetupScope::from_property(&facts.property.view()?);
    let setup = guard.setup(&scope, now).await.map_err(R::Error::from)?;
    let plan = plan_night_audit(
        actor,
        key,
        &facts,
        PmsNightAuditGuard::User {
            controls: &controls,
            setup: &setup,
            scope: &scope,
        },
        command,
        now,
    )?;
    repository
        .commit(actor, key, &request_hash, plan, now)
        .await
}

pub async fn pms_night_audit_step<R>(
    actor: &PmsNightAuditActor,
    key: &CommandKey,
    command: &PmsNightAuditCommand,
    repository: &mut R,
    now: i64,
) -> Result<PmsNightAuditResult, R::Error>
where
    R: PmsNightAuditRepository,
{
    let mut posting = PmsNightPostingUnbound;
    pms_night_audit_step_with_posting(actor, key, command, repository, &mut posting, now).await
}

pub async fn pms_night_audit_step_with_posting<R, P>(
    actor: &PmsNightAuditActor,
    key: &CommandKey,
    command: &PmsNightAuditCommand,
    repository: &mut R,
    posting: &mut P,
    now: i64,
) -> Result<PmsNightAuditResult, R::Error>
where
    R: PmsNightAuditRepository,
    P: PmsNightPostingPort,
    R::Error: From<P::Error>,
{
    pms_night_audit_step_inner(
        actor,
        key,
        command,
        repository,
        NightPosting::Explicit(posting),
        now,
    )
    .await
}

pub async fn pms_night_audit_step_on_repository<R>(
    actor: &PmsNightAuditActor,
    key: &CommandKey,
    command: &PmsNightAuditCommand,
    repository: &mut R,
    now: i64,
) -> Result<PmsNightAuditResult, R::Error>
where
    R: PmsNightAuditRepository,
{
    pms_night_audit_step_inner::<R, PmsNightPostingUnbound>(
        actor,
        key,
        command,
        repository,
        NightPosting::Repository,
        now,
    )
    .await
}

enum NightPosting<'a, P> {
    Explicit(&'a mut P),
    Repository,
}

async fn pms_night_audit_step_inner<R, P>(
    actor: &PmsNightAuditActor,
    key: &CommandKey,
    command: &PmsNightAuditCommand,
    repository: &mut R,
    mut posting: NightPosting<'_, P>,
    now: i64,
) -> Result<PmsNightAuditResult, R::Error>
where
    R: PmsNightAuditRepository,
    P: PmsNightPostingPort,
    R::Error: From<P::Error>,
{
    if command.operation() != PmsNightAuditOperation::Step || !command.worker {
        return Err(invalid().into());
    }
    actor.require_command(command.operation(), true, now)?;
    command.validate()?;
    let request_hash = night_audit_request_hash(actor, command)?;
    if let Some(result) = repository.replay(key, &request_hash, command).await? {
        if !fits_replay(command, &result) {
            return Err(replay_shape_invalid().into());
        }
        return Ok(result);
    }
    let mut facts = repository.load(actor, command).await?;
    require_scope(actor, command, &facts)?;
    let scope = PmsNightPostingScope {
        company_id: facts.property.company_id.clone(),
        branch_id: Some(facts.property.branch_id.clone()),
        property_id: facts.property.id.clone(),
        business_date: facts.property.business_date.clone(),
        actor_id: actor.board.user_id.clone(),
    };
    let max_rounds = MAX_STAYS / NIGHT_POSTING_BATCH + 1;
    for _ in 0..max_rounds {
        let charges = required_night_charges(&facts)?;
        if charges.is_empty() {
            break;
        }
        let entries = match &mut posting {
            NightPosting::Explicit(port) => port
                .post_room_nights(&scope, key, &charges, now)
                .await
                .map_err(R::Error::from)?,
            NightPosting::Repository => {
                repository
                    .post_room_nights(&scope, key, &charges, now)
                    .await?
            }
        };
        if !posted_night_entries_cover(&charges, &entries) {
            return Err(posting_invalid().into());
        }
        facts.night_entries.extend(entries);
    }
    if required_night_charges(&facts)?.is_empty() && outstanding_night_count(&facts)? == 0 {
        let plan = plan_night_audit(actor, key, &facts, PmsNightAuditGuard::Worker, command, now)?;
        return repository
            .commit(actor, key, &request_hash, plan, now)
            .await;
    }
    Err(posting_port_required().into())
}

/// The receipt is the retained outcome for this exact request hash, so this
/// only checks that its identity shape can still satisfy the command.
fn fits_replay(command: &PmsNightAuditCommand, result: &PmsNightAuditResult) -> bool {
    result.property_id == command.property_id
        && result.version >= 1
        && (command.result_id_is_target() == (command.target_id() == Some(result.id.as_str())))
}

fn require_scope(
    actor: &PmsNightAuditActor,
    command: &PmsNightAuditCommand,
    facts: &PmsNightAuditFacts,
) -> Result<(), BusinessError> {
    if facts.property.id != command.property_id
        || facts.property.company_id != actor.board.company_id
        || actor
            .board
            .branch_id
            .as_ref()
            .is_some_and(|branch| branch != &facts.property.branch_id)
    {
        return Err(crate::domain::room_board::not_found());
    }
    if command.night_id.is_some()
        && facts
            .night
            .as_ref()
            .is_none_or(|night| Some(night.id.as_str()) != command.target_id())
    {
        return Err(crate::domain::room_board::record_not_found());
    }
    Ok(())
}

/// Stable request fingerprint used by the command receipt. It covers the same
/// actor, Company/branch scope, operation, target property/night and bounded
/// input as the retained command receipt.
pub fn night_audit_request_hash(
    actor: &PmsNightAuditActor,
    command: &PmsNightAuditCommand,
) -> Result<String, BusinessError> {
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Fingerprint<'a> {
        actor: &'a str,
        assignment: &'a str,
        role: &'a str,
        revision: i64,
        assignment_version: i64,
        company: &'a str,
        branch: Option<&'a str>,
        department: Option<&'a str>,
        operation: &'a str,
        record_id: &'a str,
        worker: bool,
        expected_version: Option<i64>,
    }
    let value = Fingerprint {
        actor: &actor.board.user_id,
        assignment: &actor.assignment_id,
        role: &actor.role,
        revision: actor.revision,
        assignment_version: actor.assignment_version,
        company: &actor.board.company_id,
        branch: actor.board.branch_id.as_deref(),
        department: actor.board.department_id.as_deref(),
        operation: command.operation().as_str(),
        record_id: command.target_id().unwrap_or(&command.property_id),
        worker: command.worker,
        expected_version: command.expected_version,
    };
    let payload = serde_json::to_vec(&value).map_err(|_| invalid())?;
    Ok(format!("{:x}", Sha256::digest(payload)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::room_board::{PmsBoardActor, PmsPropertyRow};

    fn actor() -> PmsNightAuditActor {
        PmsNightAuditActor {
            board: PmsBoardActor {
                user_id: "night-auditor".into(),
                company_id: "company".into(),
                branch_id: Some("branch".into()),
                department_id: None,
                permissions: vec!["pms.read".into(), "pms.audit".into()],
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            assignment_id: "assignment".into(),
            role: "pms_night_auditor".into(),
            revision: 1,
            assignment_version: 1,
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("night-step-key-1").unwrap()
    }

    fn step_command() -> PmsNightAuditCommand {
        PmsNightAuditCommand {
            operation: PmsNightAuditOperation::Step,
            property_id: "property".into(),
            expected_version: None,
            night_id: Some("night-1".into()),
            worker: true,
        }
    }

    fn record(id: &str, kind: &str, data: serde_json::Value) -> PmsRecord {
        PmsRecord {
            id: id.into(),
            kind: kind.into(),
            version: 1,
            updated_at: 1,
            data,
        }
    }

    fn priced_stay(id: &str) -> PmsRecord {
        record(
            id,
            "stay",
            serde_json::json!({
                "state": "in_house",
                "arrival": "2026-11-03",
                "departure": "2026-11-06",
                "roomId": "room-a",
                "guestAccountId": format!("account-{id}"),
                "prices": [{"date": "2026-11-04", "net": 200, "service": 20, "tax": 14, "total": 234}],
            }),
        )
    }

    fn posted_entry(charge: &PmsNightCharge) -> PmsRecord {
        record(
            &format!("entry-{}", charge.stay_id),
            "entry",
            serde_json::json!({
                "guestAccountId": charge.guest_account_id,
                "stayId": charge.stay_id,
                "date": charge.date,
                "kind": "charge",
                "description": charge.description,
                "net": charge.net,
                "service": charge.service,
                "tax": charge.tax,
                "total": charge.total,
                "sourceKey": charge.source_key,
            }),
        )
    }

    fn step_facts(stays: Vec<PmsRecord>) -> PmsNightAuditFacts {
        let property = PmsPropertyRow {
            id: "property".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            name: "Hotel".into(),
            business_date: "2026-11-04".into(),
            state: "closing".into(),
            config_json: "{}".into(),
            version: 1,
        };
        let mut facts = PmsNightAuditFacts::empty(property);
        facts.night = Some(record(
            "night-1",
            "night",
            serde_json::json!({"date": "2026-11-04", "state": "pending", "initiatedBy": "night-auditor", "message": ""}),
        ));
        facts.stays = stays;
        facts.room_types = vec![record(
            "type-1",
            "room_type",
            serde_json::json!({"name": "type-1"}),
        )];
        facts.rooms = vec![record(
            "room-a",
            "room",
            serde_json::json!({"typeId": "type-1", "active": true, "cleaningCycle": 0}),
        )];
        facts
    }

    struct MemRepo {
        facts: PmsNightAuditFacts,
        replay: Option<PmsNightAuditResult>,
        commits: usize,
        repo_calls: Vec<usize>,
    }

    impl PmsNightAuditRepository for MemRepo {
        type Error = BusinessError;

        fn replay<'a>(
            &'a mut self,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            _command: &'a PmsNightAuditCommand,
        ) -> PmsBoardFuture<'a, Option<PmsNightAuditResult>, Self::Error> {
            Box::pin(async move { Ok(self.replay.clone()) })
        }

        fn load<'a>(
            &'a mut self,
            _actor: &'a PmsNightAuditActor,
            _command: &'a PmsNightAuditCommand,
        ) -> PmsBoardFuture<'a, PmsNightAuditFacts, Self::Error> {
            Box::pin(async move { Ok(self.facts.clone()) })
        }

        fn commit<'a>(
            &'a mut self,
            _actor: &'a PmsNightAuditActor,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            plan: PmsNightAuditPlan,
            _now: i64,
        ) -> PmsBoardFuture<'a, PmsNightAuditResult, Self::Error> {
            Box::pin(async move {
                self.commits += 1;
                Ok(plan.result)
            })
        }

        fn post_room_nights<'a>(
            &'a mut self,
            _scope: &'a PmsNightPostingScope,
            _key: &'a CommandKey,
            charges: &'a [PmsNightCharge],
            _now: i64,
        ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
            Box::pin(async move {
                self.repo_calls.push(charges.len());
                Ok(charges.iter().map(posted_entry).collect())
            })
        }
    }

    #[derive(Clone, Copy, Eq, PartialEq)]
    enum Mode {
        Exact,
        Short,
        Fail,
    }

    struct FakePosting {
        mode: Mode,
        calls: Vec<usize>,
    }

    impl PmsNightPostingPort for FakePosting {
        type Error = BusinessError;

        fn post_room_nights<'a>(
            &'a mut self,
            _scope: &'a PmsNightPostingScope,
            _key: &'a CommandKey,
            charges: &'a [PmsNightCharge],
            _now: i64,
        ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
            Box::pin(async move {
                self.calls.push(charges.len());
                match self.mode {
                    Mode::Exact => Ok(charges.iter().map(posted_entry).collect()),
                    Mode::Short => Ok(Vec::new()),
                    Mode::Fail => Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "PMS_FAKE_PORT",
                        "fake posting failure",
                    )),
                }
            })
        }
    }

    #[tokio::test]
    async fn unbound_port_fails_closed_without_committing() {
        let mut repo = MemRepo {
            facts: step_facts(vec![priced_stay("stay-1")]),
            replay: None,
            commits: 0,
            repo_calls: Vec::new(),
        };
        let error = pms_night_audit_step(&actor(), &key(), &step_command(), &mut repo, 5_000)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_NIGHT_POSTING_PORT_REQUIRED");
        assert_eq!(repo.commits, 0);
    }

    #[tokio::test]
    async fn unbound_port_completes_when_nothing_is_outstanding() {
        let mut facts = step_facts(vec![priced_stay("stay-1")]);
        facts.night_entries = vec![record(
            "entry-1",
            "entry",
            serde_json::json!({
                "guestAccountId": "account-stay-1",
                "stayId": "stay-1",
                "date": "2026-11-04",
                "kind": "charge",
                "description": "Room charge 2026-11-04",
                "net": 200,
                "service": 20,
                "tax": 14,
                "total": 234,
                "sourceKey": "night:stay-1:2026-11-04",
            }),
        )];
        let mut repo = MemRepo {
            facts,
            replay: None,
            commits: 0,
            repo_calls: Vec::new(),
        };
        let result = pms_night_audit_step(&actor(), &key(), &step_command(), &mut repo, 5_000)
            .await
            .unwrap();
        assert_eq!(result.id, "night-1");
        assert_eq!(repo.commits, 1);
    }

    #[tokio::test]
    async fn unrelated_entry_does_not_complete_the_close() {
        let mut facts = step_facts(vec![priced_stay("stay-1")]);
        facts.night_entries = vec![record(
            "entry-1",
            "entry",
            serde_json::json!({"sourceKey": "night:stay-1:2026-11-04"}),
        )];
        let mut repo = MemRepo {
            facts,
            replay: None,
            commits: 0,
            repo_calls: Vec::new(),
        };
        let error = pms_night_audit_step(&actor(), &key(), &step_command(), &mut repo, 5_000)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_NIGHT_POSTING_PORT_REQUIRED");
        assert_eq!(repo.commits, 0);
    }

    #[tokio::test]
    async fn bound_port_posts_the_required_batch_and_completes() {
        let mut repo = MemRepo {
            facts: step_facts(vec![priced_stay("stay-1")]),
            replay: None,
            commits: 0,
            repo_calls: Vec::new(),
        };
        let mut posting = FakePosting {
            mode: Mode::Exact,
            calls: Vec::new(),
        };
        let result = pms_night_audit_step_with_posting(
            &actor(),
            &key(),
            &step_command(),
            &mut repo,
            &mut posting,
            5_000,
        )
        .await
        .unwrap();
        assert_eq!(result.id, "night-1");
        assert_eq!(posting.calls, vec![1]);
        assert_eq!(repo.commits, 1);
    }

    #[tokio::test]
    async fn short_posting_result_never_commits() {
        let mut repo = MemRepo {
            facts: step_facts(vec![priced_stay("stay-1")]),
            replay: None,
            commits: 0,
            repo_calls: Vec::new(),
        };
        let mut posting = FakePosting {
            mode: Mode::Short,
            calls: Vec::new(),
        };
        let error = pms_night_audit_step_with_posting(
            &actor(),
            &key(),
            &step_command(),
            &mut repo,
            &mut posting,
            5_000,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_NIGHT_POSTING_INVALID");
        assert_eq!(repo.commits, 0);
    }

    #[tokio::test]
    async fn posting_error_propagates_without_committing() {
        let mut repo = MemRepo {
            facts: step_facts(vec![priced_stay("stay-1")]),
            replay: None,
            commits: 0,
            repo_calls: Vec::new(),
        };
        let mut posting = FakePosting {
            mode: Mode::Fail,
            calls: Vec::new(),
        };
        let error = pms_night_audit_step_with_posting(
            &actor(),
            &key(),
            &step_command(),
            &mut repo,
            &mut posting,
            5_000,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_FAKE_PORT");
        assert_eq!(repo.commits, 0);
    }

    #[tokio::test]
    async fn replay_skips_the_posting_port() {
        let mut repo = MemRepo {
            facts: step_facts(vec![priced_stay("stay-1")]),
            replay: Some(PmsNightAuditResult {
                id: "night-1".into(),
                property_id: "property".into(),
                version: 2,
            }),
            commits: 0,
            repo_calls: Vec::new(),
        };
        let mut posting = FakePosting {
            mode: Mode::Exact,
            calls: Vec::new(),
        };
        let result = pms_night_audit_step_with_posting(
            &actor(),
            &key(),
            &step_command(),
            &mut repo,
            &mut posting,
            5_000,
        )
        .await
        .unwrap();
        assert_eq!(result.version, 2);
        assert!(posting.calls.is_empty());
        assert_eq!(repo.commits, 0);
    }

    #[tokio::test]
    async fn posting_batches_follow_the_retained_stay_bound() {
        let stays = (1..=26)
            .map(|n| priced_stay(&format!("stay-{n:02}")))
            .collect::<Vec<_>>();
        let mut repo = MemRepo {
            facts: step_facts(stays),
            replay: None,
            commits: 0,
            repo_calls: Vec::new(),
        };
        let mut posting = FakePosting {
            mode: Mode::Exact,
            calls: Vec::new(),
        };
        let result = pms_night_audit_step_with_posting(
            &actor(),
            &key(),
            &step_command(),
            &mut repo,
            &mut posting,
            5_000,
        )
        .await
        .unwrap();
        assert_eq!(result.id, "night-1");
        assert_eq!(posting.calls, vec![25, 1]);
        assert_eq!(repo.commits, 1);
    }

    struct BareRepo(MemRepo);

    impl PmsNightAuditRepository for BareRepo {
        type Error = BusinessError;

        fn replay<'a>(
            &'a mut self,
            key: &'a CommandKey,
            request_hash: &'a str,
            command: &'a PmsNightAuditCommand,
        ) -> PmsBoardFuture<'a, Option<PmsNightAuditResult>, Self::Error> {
            self.0.replay(key, request_hash, command)
        }

        fn load<'a>(
            &'a mut self,
            actor: &'a PmsNightAuditActor,
            command: &'a PmsNightAuditCommand,
        ) -> PmsBoardFuture<'a, PmsNightAuditFacts, Self::Error> {
            self.0.load(actor, command)
        }

        fn commit<'a>(
            &'a mut self,
            actor: &'a PmsNightAuditActor,
            key: &'a CommandKey,
            request_hash: &'a str,
            plan: PmsNightAuditPlan,
            now: i64,
        ) -> PmsBoardFuture<'a, PmsNightAuditResult, Self::Error> {
            self.0.commit(actor, key, request_hash, plan, now)
        }
    }

    #[tokio::test]
    async fn repository_posting_posts_the_required_batch_and_completes() {
        let mut repo = MemRepo {
            facts: step_facts(vec![priced_stay("stay-1")]),
            replay: None,
            commits: 0,
            repo_calls: Vec::new(),
        };
        let result =
            pms_night_audit_step_on_repository(&actor(), &key(), &step_command(), &mut repo, 5_000)
                .await
                .unwrap();
        assert_eq!(result.id, "night-1");
        assert_eq!(repo.repo_calls, vec![1]);
        assert_eq!(repo.commits, 1);
    }

    #[tokio::test]
    async fn repository_default_posting_fails_closed_without_committing() {
        let mut repo = BareRepo(MemRepo {
            facts: step_facts(vec![priced_stay("stay-1")]),
            replay: None,
            commits: 0,
            repo_calls: Vec::new(),
        });
        let error =
            pms_night_audit_step_on_repository(&actor(), &key(), &step_command(), &mut repo, 5_000)
                .await
                .unwrap_err();
        assert_eq!(error.code, "PMS_NIGHT_POSTING_PORT_REQUIRED");
        assert_eq!(repo.0.commits, 0);
        assert!(repo.0.repo_calls.is_empty());
    }

    #[tokio::test]
    async fn repository_posting_skips_on_replay() {
        let mut repo = MemRepo {
            facts: step_facts(vec![priced_stay("stay-1")]),
            replay: Some(PmsNightAuditResult {
                id: "night-1".into(),
                property_id: "property".into(),
                version: 2,
            }),
            commits: 0,
            repo_calls: Vec::new(),
        };
        let result =
            pms_night_audit_step_on_repository(&actor(), &key(), &step_command(), &mut repo, 5_000)
                .await
                .unwrap();
        assert_eq!(result.version, 2);
        assert!(repo.repo_calls.is_empty());
        assert_eq!(repo.commits, 0);
    }
}
