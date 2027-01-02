//! Native PMS guest-account, charge, adjustment and transfer orchestration.
//!
//! The repository owns only PMS rows under the caller's serializable unit.
//! Current Account/assignment authority is a public port supplied by
//! composition; this use case never mints an actor, Company, permission or
//! staff label. Cash/card settlement, refunds, invoice/credit-note issuance and
//! journal posting stay outside this owner port.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::guest_account::{
    PmsGuestAccountActor, PmsGuestAccountCommand, PmsGuestAccountFacts, PmsGuestAccountInput,
    PmsGuestAccountPlan, PmsGuestAccountResult, invalid, plan_guest_account,
};
use crate::domain::room_board::{not_found, record_not_found};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sha2::{Digest, Sha256};

pub trait PmsGuestAccountRepository: Send {
    type Error: From<BusinessError> + Send;
    /// Replay one committed receipt for this exact command key. A mismatched
    /// request hash is an idempotency conflict, never a second write.
    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsGuestAccountCommand,
    ) -> PmsBoardFuture<'a, Option<PmsGuestAccountResult>, Self::Error>;
    /// Lock the property row and load every owner fact this command needs.
    fn load<'a>(
        &'a mut self,
        actor: &'a PmsGuestAccountActor,
        command: &'a PmsGuestAccountCommand,
    ) -> PmsBoardFuture<'a, PmsGuestAccountFacts, Self::Error>;
    /// Persist the planned rows, property version, receipt, audit and outbox
    /// together in the caller's serializable transaction.
    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsGuestAccountActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsGuestAccountPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsGuestAccountResult, Self::Error>;
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "The retained result is unavailable.",
    )
}

/// Execute one retained guest-account/charge command as one idempotent owner
/// command.
pub async fn pms_guest_account<R>(
    actor: &PmsGuestAccountActor,
    key: &CommandKey,
    command: &PmsGuestAccountCommand,
    repository: &mut R,
    now: i64,
) -> Result<PmsGuestAccountResult, R::Error>
where
    R: PmsGuestAccountRepository,
{
    actor.require_command(command.operation(), now)?;
    let mut normalized = command.clone();
    normalized.normalize();
    normalized.validate()?;
    let request_hash = guest_account_request_hash(actor, &normalized)?;
    if let Some(result) = repository.replay(key, &request_hash, &normalized).await? {
        if result.property_id != normalized.property_id
            || result.version != normalized.expected_version + 1
            || result.id.is_empty()
            || result.account_id.is_empty()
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
    match &normalized.input {
        PmsGuestAccountInput::Create(_) if facts.guest.is_none() => {
            return Err(record_not_found().into());
        }
        PmsGuestAccountInput::Transfer(_) => {
            if facts.original_entry.is_none() || facts.destination.is_none() {
                return Err(record_not_found().into());
            }
        }
        PmsGuestAccountInput::Adjustment(input)
            if !input.original_entry_id.is_empty() && facts.original_entry.is_none() =>
        {
            return Err(record_not_found().into());
        }
        PmsGuestAccountInput::Credit(_) if facts.credit.is_none() => {
            return Err(record_not_found().into());
        }
        PmsGuestAccountInput::Merge(_) if facts.destination.is_none() => {
            return Err(record_not_found().into());
        }
        _ => {}
    }
    if normalized.input.account_id().is_some() && facts.account.is_none() {
        return Err(record_not_found().into());
    }
    let plan = plan_guest_account(actor, key, &facts, &normalized, now)?;
    repository
        .commit(actor, key, &request_hash, plan, now)
        .await
}

/// Stable request fingerprint used by the command receipt. It covers the same
/// actor, Company/branch scope, operation, target property/account/entry and
/// bounded input as the retained command receipt.
pub fn guest_account_request_hash(
    actor: &PmsGuestAccountActor,
    command: &PmsGuestAccountCommand,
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
        #[serde(rename = "guest_account.create")]
        Create {
            guest_id: &'a str,
            reservation_id: &'a str,
            name: &'a str,
        },
        #[serde(rename = "guest_account.update")]
        Update { account_id: &'a str, name: &'a str },
        #[serde(rename = "charge.add")]
        ChargeAdd {
            account_id: &'a str,
            price: i64,
            description: &'a str,
            stay_id: &'a str,
            source_key: &'a str,
        },
        #[serde(rename = "charge.import_pos")]
        ChargeImport {
            account_id: &'a str,
            stay_id: &'a str,
            source_key: &'a str,
            description: &'a str,
            net: i64,
            service: i64,
            tax: i64,
            total: i64,
        },
        #[serde(rename = "guest_account.adjustment")]
        Adjustment {
            account_id: &'a str,
            original_entry_id: &'a str,
            description: &'a str,
            net: i64,
            service: i64,
            tax: i64,
            total: i64,
            source_key: &'a str,
        },
        #[serde(rename = "guest_account.transfer")]
        Transfer {
            entry_id: &'a str,
            to_account_id: &'a str,
            reason: &'a str,
        },
        #[serde(rename = "guest_account.credit")]
        Credit {
            account_id: &'a str,
            credit_id: &'a str,
        },
        #[serde(rename = "guest_account.close")]
        Close { account_id: &'a str },
        #[serde(rename = "guest_account.merge")]
        Merge {
            account_id: &'a str,
            to_account_id: &'a str,
        },
        #[serde(rename = "charge.correction.request")]
        CorrectionRequest { entry_id: &'a str, reason: &'a str },
        #[serde(rename = "charge.correction.review")]
        CorrectionReview {
            correction_id: &'a str,
            expected_version: i64,
            approve: bool,
            reason: &'a str,
        },
    }
    let input = match &command.input {
        PmsGuestAccountInput::Create(input) => Input::Create {
            guest_id: &input.guest_id,
            reservation_id: &input.reservation_id,
            name: &input.name,
        },
        PmsGuestAccountInput::Update(input) => Input::Update {
            account_id: &input.account_id,
            name: &input.name,
        },
        PmsGuestAccountInput::ChargeAdd(input) => Input::ChargeAdd {
            account_id: &input.account_id,
            price: input.price,
            description: &input.description,
            stay_id: &input.stay_id,
            source_key: &input.source_key,
        },
        PmsGuestAccountInput::ChargeImport(input) => Input::ChargeImport {
            account_id: &input.account_id,
            stay_id: &input.stay_id,
            source_key: &input.source_key,
            description: &input.description,
            net: input.net,
            service: input.service,
            tax: input.tax,
            total: input.total,
        },
        PmsGuestAccountInput::Adjustment(input) => Input::Adjustment {
            account_id: &input.account_id,
            original_entry_id: &input.original_entry_id,
            description: &input.description,
            net: input.net,
            service: input.service,
            tax: input.tax,
            total: input.total,
            source_key: &input.source_key,
        },
        PmsGuestAccountInput::Transfer(input) => Input::Transfer {
            entry_id: &input.entry_id,
            to_account_id: &input.to_account_id,
            reason: &input.reason,
        },
        PmsGuestAccountInput::Credit(input) => Input::Credit {
            account_id: &input.account_id,
            credit_id: &input.credit_id,
        },
        PmsGuestAccountInput::Close(input) => Input::Close {
            account_id: &input.account_id,
        },
        PmsGuestAccountInput::Merge(input) => Input::Merge {
            account_id: &input.account_id,
            to_account_id: &input.to_account_id,
        },
        PmsGuestAccountInput::CorrectionRequest(input) => Input::CorrectionRequest {
            entry_id: &input.entry_id,
            reason: &input.reason,
        },
        PmsGuestAccountInput::CorrectionReview(input) => Input::CorrectionReview {
            correction_id: &input.correction_id,
            expected_version: input.expected_version,
            approve: input.approve,
            reason: &input.reason,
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
    use crate::domain::guest_account::{
        PmsCorrectionRequestInput, PmsCorrectionReviewInput, PmsGuestAccountCloseInput,
        PmsGuestAccountCreditInput, PmsGuestAccountMergeInput,
    };
    use crate::domain::room_board::{PmsBoardActor, PmsPropertyRow, PmsRecord};

    const NOW: i64 = 5_000;

    fn actor() -> PmsGuestAccountActor {
        PmsGuestAccountActor {
            board: PmsBoardActor {
                user_id: "user".into(),
                company_id: "company".into(),
                branch_id: Some("north".into()),
                department_id: None,
                permissions: vec!["pms.read".into(), "pms.cashier".into()],
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            person_user_ids: vec!["user".into()],
            assignment_id: "assignment".into(),
            role: "cashier".into(),
            revision: 1,
            assignment_version: 1,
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

    fn acct(id: &str, state: &str, due: i64) -> PmsRecord {
        record(
            id,
            "guest_account",
            serde_json::json!({
                "guestId": "guest-1",
                "reservationId": "reservation-1",
                "name": "Ada Guest",
                "partyId": "",
                "state": state,
                "due": due,
                "advance": 0,
                "advanceTax": 0,
                "deposit": 0,
                "invoiceId": "",
            }),
        )
    }

    fn facts() -> PmsGuestAccountFacts {
        let property = PmsPropertyRow {
            id: "property".into(),
            company_id: "company".into(),
            branch_id: "north".into(),
            name: "Hotel".into(),
            business_date: "2026-11-04".into(),
            state: "open".into(),
            config_json: "{\"taxBps\":700,\"serviceBps\":1000,\"approvedBy\":\"reviewer\"}".into(),
            version: 1,
        };
        let mut facts = PmsGuestAccountFacts::empty(property);
        facts.account = Some(acct("account-1", "open", 100));
        facts.credit = Some(record(
            "credit-1",
            "credit",
            serde_json::json!({
                "partyId": "party-1",
                "limit": 1000,
                "terms": 30,
                "state": "approved",
                "requestedBy": "maker",
                "approvedBy": "",
            }),
        ));
        facts
    }

    struct Fake {
        facts: PmsGuestAccountFacts,
        replay: Option<PmsGuestAccountResult>,
        loads: usize,
        commits: usize,
    }

    impl PmsGuestAccountRepository for Fake {
        type Error = BusinessError;

        fn replay<'a>(
            &'a mut self,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            _command: &'a PmsGuestAccountCommand,
        ) -> PmsBoardFuture<'a, Option<PmsGuestAccountResult>, Self::Error> {
            Box::pin(async move { Ok(self.replay.clone()) })
        }

        fn load<'a>(
            &'a mut self,
            _actor: &'a PmsGuestAccountActor,
            _command: &'a PmsGuestAccountCommand,
        ) -> PmsBoardFuture<'a, PmsGuestAccountFacts, Self::Error> {
            self.loads += 1;
            Box::pin(async move { Ok(self.facts.clone()) })
        }

        fn commit<'a>(
            &'a mut self,
            _actor: &'a PmsGuestAccountActor,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            plan: PmsGuestAccountPlan,
            _now: i64,
        ) -> PmsBoardFuture<'a, PmsGuestAccountResult, Self::Error> {
            self.commits += 1;
            Box::pin(async move { Ok(plan.result) })
        }
    }

    fn credit_cmd() -> PmsGuestAccountCommand {
        PmsGuestAccountCommand {
            operation: crate::domain::guest_account::PmsGuestAccountOperation::Credit,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsGuestAccountInput::Credit(PmsGuestAccountCreditInput {
                account_id: "account-1".into(),
                credit_id: "credit-1".into(),
            }),
        }
    }

    #[tokio::test]
    async fn credit_commits_once_then_replays_without_reload() {
        let key = CommandKey::new("guest-account-0001").unwrap();
        let mut fake = Fake {
            facts: facts(),
            replay: None,
            loads: 0,
            commits: 0,
        };
        let result = pms_guest_account(&actor(), &key, &credit_cmd(), &mut fake, NOW)
            .await
            .unwrap();
        assert_eq!(result.id, "account-1");
        assert_eq!(result.state, "credit");
        assert_eq!(result.version, 2);
        assert_eq!(fake.loads, 1);
        assert_eq!(fake.commits, 1);
        fake.replay = Some(result.clone());
        let replayed = pms_guest_account(&actor(), &key, &credit_cmd(), &mut fake, NOW)
            .await
            .unwrap();
        assert_eq!(replayed, result);
        assert_eq!(fake.loads, 1);
        assert_eq!(fake.commits, 1);
    }

    #[tokio::test]
    async fn missing_credit_and_destination_facts_never_commit() {
        let key = CommandKey::new("guest-account-0002").unwrap();
        let mut missing = facts();
        missing.credit = None;
        let mut fake = Fake {
            facts: missing,
            replay: None,
            loads: 0,
            commits: 0,
        };
        let error = pms_guest_account(&actor(), &key, &credit_cmd(), &mut fake, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
        assert_eq!(fake.commits, 0);
        let merge = PmsGuestAccountCommand {
            operation: crate::domain::guest_account::PmsGuestAccountOperation::Merge,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsGuestAccountInput::Merge(PmsGuestAccountMergeInput {
                account_id: "account-1".into(),
                to_account_id: "account-2".into(),
            }),
        };
        let error = pms_guest_account(&actor(), &key, &merge, &mut fake, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
        assert_eq!(fake.commits, 0);
    }

    #[test]
    fn request_hash_distinguishes_lifecycle_operations() {
        let credit = guest_account_request_hash(&actor(), &credit_cmd()).unwrap();
        let again = guest_account_request_hash(&actor(), &credit_cmd()).unwrap();
        assert_eq!(credit, again);
        let close = PmsGuestAccountCommand {
            operation: crate::domain::guest_account::PmsGuestAccountOperation::Close,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsGuestAccountInput::Close(PmsGuestAccountCloseInput {
                account_id: "account-1".into(),
            }),
        };
        let close_hash = guest_account_request_hash(&actor(), &close).unwrap();
        assert_ne!(credit, close_hash);
        let request = PmsGuestAccountCommand {
            operation: crate::domain::guest_account::PmsGuestAccountOperation::CorrectionRequest,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsGuestAccountInput::CorrectionRequest(PmsCorrectionRequestInput {
                entry_id: "entry-1".into(),
                reason: "Wrong charge posted".into(),
            }),
        };
        let review = PmsGuestAccountCommand {
            operation: crate::domain::guest_account::PmsGuestAccountOperation::CorrectionReview,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsGuestAccountInput::CorrectionReview(PmsCorrectionReviewInput {
                correction_id: "pms-correction-1".into(),
                expected_version: 1,
                approve: true,
                reason: "Confirmed incorrect charge".into(),
            }),
        };
        let request_hash = guest_account_request_hash(&actor(), &request).unwrap();
        let review_hash = guest_account_request_hash(&actor(), &review).unwrap();
        assert_ne!(request_hash, credit);
        assert_ne!(review_hash, request_hash);
        assert_eq!(
            guest_account_request_hash(&actor(), &request).unwrap(),
            request_hash
        );
    }
}
