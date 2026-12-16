//! Native PMS guest directory orchestration.
//!
//! The repository owns only PMS rows under the caller's serializable
//! unit. Current Account/assignment authority is supplied by
//! composition; this use case never mints an actor, Company,
//! permission or staff label.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::guest::{
    PmsGuestActor, PmsGuestCommand, PmsGuestFacts, PmsGuestInput, PmsGuestPlan, PmsGuestResult,
    invalid, plan_guest,
};
use crate::domain::room_board::{not_found, record_not_found};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sha2::{Digest, Sha256};

pub trait PmsGuestRepository: Send {
    type Error: From<BusinessError> + Send;
    /// Replay one committed receipt for this exact command key. A mismatched
    /// request hash is an idempotency conflict, never a second write.
    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsGuestCommand,
    ) -> PmsBoardFuture<'a, Option<PmsGuestResult>, Self::Error>;
    /// Lock the property row and load every owner fact this command needs.
    fn load<'a>(
        &'a mut self,
        actor: &'a PmsGuestActor,
        command: &'a PmsGuestCommand,
    ) -> PmsBoardFuture<'a, PmsGuestFacts, Self::Error>;
    /// Persist the planned rows, property version, receipt, audit and
    /// outbox together in the caller's serializable transaction.
    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsGuestActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsGuestPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsGuestResult, Self::Error>;
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "The retained result is unavailable.",
    )
}

/// Execute one retained guest directory command as one idempotent owner
/// command.
pub async fn pms_guest<R>(
    actor: &PmsGuestActor,
    key: &CommandKey,
    command: &PmsGuestCommand,
    repository: &mut R,
    now: i64,
) -> Result<PmsGuestResult, R::Error>
where
    R: PmsGuestRepository,
{
    actor.require_command(command.operation(), now)?;
    let mut normalized = command.clone();
    normalized.normalize();
    normalized.validate()?;
    let request_hash = guest_request_hash(actor, &normalized)?;
    if let Some(result) = repository.replay(key, &request_hash, &normalized).await? {
        if result.property_id != normalized.property_id
            || result.version != normalized.expected_version + 1
            || result.id.is_empty()
        {
            return Err(idempotency_conflict().into());
        }
        return Ok(result);
    }
    let facts = repository.load(actor, &normalized).await?;
    if facts.property.id != normalized.property_id
        || facts.property.company_id != actor.board.company_id
    {
        return Err(not_found().into());
    }
    let names_guest = match &normalized.input {
        PmsGuestInput::Save(input) => input.id.is_some(),
        PmsGuestInput::ServiceRequest(_) => true,
    };
    if names_guest && facts.guest.is_none() {
        return Err(record_not_found().into());
    }
    let plan = plan_guest(actor, key, &facts, &normalized, now)?;
    repository
        .commit(actor, key, &request_hash, plan, now)
        .await
}

/// Stable request fingerprint used by the command receipt. It covers the
/// same actor, Company/branch scope, operation, target property/record
/// and bounded input as the retained receipt.
pub fn guest_request_hash(
    actor: &PmsGuestActor,
    command: &PmsGuestCommand,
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
        input: Input<'a>,
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase", tag = "kind")]
    enum Input<'a> {
        #[serde(rename = "guest.save")]
        Save {
            id: Option<&'a str>,
            name: &'a str,
            email: &'a str,
            phone: &'a str,
            nationality: &'a str,
            document_ref: &'a str,
            notes: &'a str,
            preferred_language: Option<&'a str>,
            room_preference: Option<&'a str>,
        },
        #[serde(rename = "guest.service_request")]
        ServiceRequest {
            guest_id: &'a str,
            request_id: Option<&'a str>,
            text: &'a str,
            state: &'a str,
        },
    }
    let input = match &command.input {
        PmsGuestInput::Save(input) => Input::Save {
            id: input.id.as_deref(),
            name: &input.name,
            email: &input.email,
            phone: &input.phone,
            nationality: &input.nationality,
            document_ref: &input.document_ref,
            notes: &input.notes,
            preferred_language: input.preferred_language.as_deref(),
            room_preference: input.room_preference.as_deref(),
        },
        PmsGuestInput::ServiceRequest(input) => Input::ServiceRequest {
            guest_id: &input.guest_id,
            request_id: input.request_id.as_deref(),
            text: &input.text,
            state: input.state.as_str(),
        },
    };
    let record_id = command.input.target_id().unwrap_or(&command.property_id);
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
        record_id,
        input,
    };
    let payload = serde_json::to_vec(&value).map_err(|_| invalid())?;
    Ok(format!("{:x}", Sha256::digest(payload)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::guest::{
        PmsGuestOperation, PmsGuestSaveInput, PmsServiceRequestInput, PmsServiceRequestState,
    };
    use crate::domain::room_board::{PmsBoardActor, PmsPropertyRow};
    use serde_json::json;

    const NOW: i64 = 5_000;

    fn actor() -> PmsGuestActor {
        PmsGuestActor {
            board: PmsBoardActor {
                user_id: "desk".into(),
                company_id: "company".into(),
                branch_id: Some("north".into()),
                department_id: None,
                permissions: vec!["pms.read".into(), "pms.frontdesk".into()],
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            assignment_id: "assignment".into(),
            role: "frontdesk".into(),
            revision: 1,
            assignment_version: 1,
        }
    }

    fn command() -> PmsGuestCommand {
        PmsGuestCommand {
            operation: PmsGuestOperation::ServiceRequest,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsGuestInput::ServiceRequest(PmsServiceRequestInput {
                guest_id: "guest-1".into(),
                request_id: None,
                text: "Towels".into(),
                state: PmsServiceRequestState::Open,
            }),
        }
    }

    struct FakeRepository {
        replayed: Option<PmsGuestResult>,
        facts: Option<PmsGuestFacts>,
        loads: usize,
        commits: usize,
    }

    impl PmsGuestRepository for FakeRepository {
        type Error = BusinessError;

        fn replay<'a>(
            &'a mut self,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            _command: &'a PmsGuestCommand,
        ) -> PmsBoardFuture<'a, Option<PmsGuestResult>, Self::Error> {
            Box::pin(async move { Ok(self.replayed.clone()) })
        }

        fn load<'a>(
            &'a mut self,
            _actor: &'a PmsGuestActor,
            _command: &'a PmsGuestCommand,
        ) -> PmsBoardFuture<'a, PmsGuestFacts, Self::Error> {
            Box::pin(async move {
                self.loads += 1;
                Ok(self.facts.clone().unwrap())
            })
        }

        fn commit<'a>(
            &'a mut self,
            _actor: &'a PmsGuestActor,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            plan: PmsGuestPlan,
            _now: i64,
        ) -> PmsBoardFuture<'a, PmsGuestResult, Self::Error> {
            Box::pin(async move {
                self.commits += 1;
                Ok(plan.result)
            })
        }
    }

    fn facts() -> PmsGuestFacts {
        PmsGuestFacts {
            property: PmsPropertyRow {
                id: "property".into(),
                company_id: "company".into(),
                branch_id: "north".into(),
                name: "Hotel".into(),
                business_date: "2026-11-04".into(),
                state: "open".into(),
                config_json: json!({ "approvedBy": "reviewer" }).to_string(),
                version: 1,
            },
            guest: Some(crate::domain::room_board::PmsRecord {
                id: "guest-1".into(),
                kind: "guest".into(),
                version: 1,
                updated_at: 1,
                data: json!({ "name": "Ada", "email": "", "phone": "",
                    "nationality": "", "documentRef": "", "notes": "" }),
            }),
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("guest-command-0001").unwrap()
    }

    #[tokio::test]
    async fn executes_load_then_commit() {
        let mut repository = FakeRepository {
            replayed: None,
            facts: Some(facts()),
            loads: 0,
            commits: 0,
        };
        let result = pms_guest(&actor(), &key(), &command(), &mut repository, NOW)
            .await
            .unwrap();
        assert!(result.id.starts_with("pms-guest-request-"));
        assert_eq!(repository.loads, 1);
        assert_eq!(repository.commits, 1);
    }

    #[tokio::test]
    async fn replays_without_load_or_commit() {
        let mut repository = FakeRepository {
            replayed: Some(PmsGuestResult {
                id: "req-9".into(),
                property_id: "property".into(),
                version: 2,
            }),
            facts: None,
            loads: 0,
            commits: 0,
        };
        let result = pms_guest(&actor(), &key(), &command(), &mut repository, NOW)
            .await
            .unwrap();
        assert_eq!(result.id, "req-9");
        assert_eq!(repository.loads, 0);
        assert_eq!(repository.commits, 0);
    }

    #[test]
    fn hash_covers_input() {
        let actor = actor();
        let first = guest_request_hash(&actor, &command()).unwrap();
        let mut other = command();
        other.input = PmsGuestInput::Save(PmsGuestSaveInput {
            id: None,
            name: "Ada".into(),
            email: String::new(),
            phone: String::new(),
            nationality: String::new(),
            document_ref: String::new(),
            notes: String::new(),
            preferred_language: None,
            room_preference: None,
        });
        other.operation = PmsGuestOperation::GuestSave;
        assert_ne!(first, guest_request_hash(&actor, &other).unwrap());
        assert_eq!(first, guest_request_hash(&actor, &command()).unwrap());
    }
}
