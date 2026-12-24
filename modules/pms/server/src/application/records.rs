//! Native PMS stock-record and lost-property orchestration.
//!
//! The repository owns only PMS rows under the caller's serializable
//! unit. Current Account/assignment authority is supplied by
//! composition; this use case never mints an actor, Company,
//! permission or staff label. Stock effects travel on the plan/outbox
//! payload to the composition stock port.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::records::{
    PmsRecordsActor, PmsRecordsCommand, PmsRecordsFacts, PmsRecordsInput, PmsRecordsPlan,
    PmsRecordsResult, invalid, plan_records,
};
use crate::domain::room_board::{not_found, record_not_found};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sha2::{Digest, Sha256};

pub trait PmsRecordsRepository: Send {
    type Error: From<BusinessError> + Send;
    /// Replay one committed receipt for this exact command key. A mismatched
    /// request hash is an idempotency conflict, never a second write.
    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsRecordsCommand,
    ) -> PmsBoardFuture<'a, Option<PmsRecordsResult>, Self::Error>;
    /// Lock the property row and load every owner fact this command needs.
    fn load<'a>(
        &'a mut self,
        actor: &'a PmsRecordsActor,
        key: &'a CommandKey,
        command: &'a PmsRecordsCommand,
    ) -> PmsBoardFuture<'a, PmsRecordsFacts, Self::Error>;
    /// Persist the planned rows, property version, receipt, audit and
    /// outbox together in the caller's serializable transaction.
    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsRecordsActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsRecordsPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsRecordsResult, Self::Error>;
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "The retained result is unavailable.",
    )
}

/// Execute one retained stock-record / lost-property command as one
/// idempotent owner command.
pub async fn pms_records<R>(
    actor: &PmsRecordsActor,
    key: &CommandKey,
    command: &PmsRecordsCommand,
    repository: &mut R,
    now: i64,
) -> Result<PmsRecordsResult, R::Error>
where
    R: PmsRecordsRepository,
{
    actor.require_command(command.operation(), now)?;
    let mut normalized = command.clone();
    normalized.normalize();
    normalized.validate()?;
    let request_hash = records_request_hash(actor, &normalized)?;
    if let Some(result) = repository.replay(key, &request_hash, &normalized).await? {
        if result.property_id != normalized.property_id
            || result.version != normalized.expected_version + 1
            || result.id.is_empty()
        {
            return Err(idempotency_conflict().into());
        }
        return Ok(result);
    }
    let facts = repository.load(actor, key, &normalized).await?;
    if facts.property.id != normalized.property_id
        || facts.property.company_id != actor.board.company_id
    {
        return Err(not_found().into());
    }
    let needs_item = matches!(normalized.input, PmsRecordsInput::Movement(_));
    if needs_item && facts.item.is_none() {
        return Err(record_not_found().into());
    }
    let names_lost = match &normalized.input {
        PmsRecordsInput::LostSave(input) => input.id.is_some(),
        PmsRecordsInput::LostRelease(_) => true,
        PmsRecordsInput::Movement(_) => false,
    };
    if names_lost && facts.lost.is_none() {
        return Err(record_not_found().into());
    }
    let plan = plan_records(actor, key, &facts, &normalized, now)?;
    repository
        .commit(actor, key, &request_hash, plan, now)
        .await
}

/// Stable request fingerprint used by the command receipt. It covers the
/// same actor, Company/branch scope, operation, target property/record
/// and bounded input as the retained receipt.
pub fn records_request_hash(
    actor: &PmsRecordsActor,
    command: &PmsRecordsCommand,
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
        #[serde(rename = "movement")]
        Movement {
            item_id: &'a str,
            quantity: i64,
            room_id: &'a str,
            guest_account_id: &'a str,
            reason: &'a str,
        },
        #[serde(rename = "lost.save")]
        LostSave {
            id: Option<&'a str>,
            description: &'a str,
            room_id: &'a str,
            guest_id: &'a str,
            location: &'a str,
            notes: &'a str,
            found_date: &'a str,
        },
        #[serde(rename = "lost.release")]
        LostRelease {
            id: &'a str,
            state: &'a str,
            notes: &'a str,
        },
    }
    let (input, record_id) = match &command.input {
        PmsRecordsInput::Movement(input) => (
            Input::Movement {
                item_id: &input.item_id,
                quantity: input.quantity,
                room_id: &input.room_id,
                guest_account_id: &input.guest_account_id,
                reason: &input.reason,
            },
            input.item_id.as_str(),
        ),
        PmsRecordsInput::LostSave(input) => (
            Input::LostSave {
                id: input.id.as_deref(),
                description: &input.description,
                room_id: &input.room_id,
                guest_id: &input.guest_id,
                location: &input.location,
                notes: &input.notes,
                found_date: &input.found_date,
            },
            input.id.as_deref().unwrap_or(&input.room_id),
        ),
        PmsRecordsInput::LostRelease(input) => (
            Input::LostRelease {
                id: &input.id,
                state: input.state.as_str(),
                notes: &input.notes,
            },
            input.id.as_str(),
        ),
    };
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
    use crate::domain::records::{PmsLinenPool, PmsMovementInput, PmsRecordsOperation};
    use crate::domain::room_board::{PmsBoardActor, PmsPropertyRow, PmsRecord};
    use serde_json::json;

    const NOW: i64 = 5_000;

    fn actor(housekeeping: bool) -> PmsRecordsActor {
        let mut permissions = vec!["pms.read".to_owned()];
        if housekeeping {
            permissions.push("pms.housekeeping".to_owned());
        }
        PmsRecordsActor {
            board: PmsBoardActor {
                user_id: "desk".into(),
                company_id: "company".into(),
                branch_id: Some("north".into()),
                department_id: None,
                permissions,
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            assignment_id: "assignment".into(),
            role: "desk".into(),
            revision: 1,
            assignment_version: 1,
        }
    }

    fn pool(fresh: i64, deducted: i64, legacy: i64, version: i64) -> PmsLinenPool {
        PmsLinenPool {
            item_id: "item-1".into(),
            property_id: "property".into(),
            fresh_units: fresh,
            deducted_units: deducted,
            legacy_deducted_units: legacy,
            version,
        }
    }

    fn repo() -> FakeRepo {
        let mut facts = PmsRecordsFacts::empty(PmsPropertyRow {
            id: "property".into(),
            company_id: "company".into(),
            branch_id: "north".into(),
            name: "Hotel".into(),
            business_date: "2026-11-04".into(),
            state: "open".into(),
            config_json: json!({ "approvedBy": "reviewer", "taxBps": 1000, "serviceBps": 0, "taxInclusive": false }).to_string(),
            version: 1,
        });
        facts.item = Some(PmsRecord {
            id: "item-1".into(),
            kind: "item".into(),
            version: 3,
            updated_at: 1,
            data: json!({ "name": "Towel", "kind": "linen", "productId": "prod-1", "warehouseId": "wh-1", "price": 500, "clean": 10, "issued": 4, "laundry": 2, "lost": 0 }),
        });
        facts.linen_pool = Some(pool(5, 5, 5, 1));
        FakeRepo {
            facts,
            replays: 0,
            loads: 0,
            commits: 0,
            committed: None,
            replay_result: None,
        }
    }

    fn linen_command(operation: PmsRecordsOperation, quantity: i64) -> PmsRecordsCommand {
        PmsRecordsCommand {
            operation,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsRecordsInput::Movement(PmsMovementInput {
                item_id: "item-1".into(),
                quantity,
                room_id: String::new(),
                guest_account_id: String::new(),
                reason: String::new(),
            }),
        }
    }

    fn counters(item: &PmsRecord) -> (i64, i64, i64, i64, i64) {
        (
            item.data["clean"].as_i64().unwrap(),
            item.data["issued"].as_i64().unwrap(),
            item.data["laundry"].as_i64().unwrap(),
            item.data["lost"].as_i64().unwrap(),
            item.version,
        )
    }

    struct FakeRepo {
        facts: PmsRecordsFacts,
        replays: usize,
        loads: usize,
        commits: usize,
        committed: Option<PmsRecordsPlan>,
        replay_result: Option<PmsRecordsResult>,
    }

    impl PmsRecordsRepository for FakeRepo {
        type Error = BusinessError;

        fn replay<'a>(
            &'a mut self,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            _command: &'a PmsRecordsCommand,
        ) -> PmsBoardFuture<'a, Option<PmsRecordsResult>, Self::Error> {
            Box::pin(async move {
                self.replays += 1;
                Ok(self.replay_result.clone())
            })
        }

        fn load<'a>(
            &'a mut self,
            _actor: &'a PmsRecordsActor,
            _key: &'a CommandKey,
            _command: &'a PmsRecordsCommand,
        ) -> PmsBoardFuture<'a, PmsRecordsFacts, Self::Error> {
            Box::pin(async move {
                self.loads += 1;
                Ok(self.facts.clone())
            })
        }

        fn commit<'a>(
            &'a mut self,
            _actor: &'a PmsRecordsActor,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            plan: PmsRecordsPlan,
            _now: i64,
        ) -> PmsBoardFuture<'a, PmsRecordsResult, Self::Error> {
            Box::pin(async move {
                self.commits += 1;
                let result = plan.result.clone();
                self.replay_result = Some(result.clone());
                self.committed = Some(plan);
                Ok(result)
            })
        }
    }

    #[tokio::test]
    async fn linen_issue_denied_without_housekeeping_writes_nothing() {
        let mut repository = repo();
        let before = repository.facts.item.clone().unwrap();
        let error = pms_records(
            &actor(false),
            &CommandKey::new("records-command-0001").unwrap(),
            &linen_command(PmsRecordsOperation::LinenIssue, 1),
            &mut repository,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(repository.replays, 0);
        assert_eq!(repository.loads, 0);
        assert_eq!(repository.commits, 0);
        assert!(repository.committed.is_none());
        let after = repository.facts.item.clone().unwrap();
        assert_eq!(counters(&after), counters(&before));
        assert_eq!(counters(&after), (10, 4, 2, 0, 3));
    }

    #[tokio::test]
    async fn linen_issue_within_charged_clean_writes_no_stock() {
        let mut repository = repo();
        let result = pms_records(
            &actor(true),
            &CommandKey::new("records-command-0001").unwrap(),
            &linen_command(PmsRecordsOperation::LinenIssue, 3),
            &mut repository,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(result.property_id, "property");
        assert_eq!(result.version, 2);
        assert_eq!(repository.commits, 1);
        let plan = repository.committed.unwrap();
        let updated = plan.item.clone().unwrap();
        assert_eq!(counters(&updated), (7, 7, 2, 0, 4));
        let movement = plan.new_record.clone().unwrap();
        assert_eq!(movement.data["kind"], json!("linen.issue"));
        assert!(plan.stock_effect.is_none());
        assert_eq!(plan.linen_pool, Some(pool(5, 5, 5, 1)));
    }

    #[tokio::test]
    async fn linen_issue_excess_over_charged_clean_deducts_fresh_once() {
        let mut repository = repo();
        let result = pms_records(
            &actor(true),
            &CommandKey::new("records-command-0001").unwrap(),
            &linen_command(PmsRecordsOperation::LinenIssue, 7),
            &mut repository,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(repository.commits, 1);
        let plan = repository.committed.unwrap();
        let updated = plan.item.clone().unwrap();
        assert_eq!(counters(&updated), (3, 11, 2, 0, 4));
        let movement = plan.new_record.clone().unwrap();
        let stock = plan.stock_effect.clone().unwrap();
        assert_eq!(stock.id, movement.id);
        assert_eq!(stock.id, result.id);
        assert_eq!(stock.item_id, "item-1");
        assert_eq!(stock.product_id, "prod-1");
        assert_eq!(stock.warehouse_id, "wh-1");
        assert_eq!(stock.quantity_milli, -2000);
        assert_eq!(stock.date, "2026-11-04");
        assert_eq!(stock.description, "linen.issue");
        assert_eq!(plan.linen_pool, Some(pool(3, 7, 5, 2)));
    }

    #[tokio::test]
    async fn linen_receive_with_housekeeping_writes_no_stock_and_adds_fresh() {
        let mut repository = repo();
        let result = pms_records(
            &actor(true),
            &CommandKey::new("records-command-0002").unwrap(),
            &linen_command(PmsRecordsOperation::LinenReceive, 3),
            &mut repository,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(result.version, 2);
        assert_eq!(repository.commits, 1);
        let plan = repository.committed.unwrap();
        let updated = plan.item.clone().unwrap();
        assert_eq!(counters(&updated), (13, 4, 2, 0, 4));
        let movement = plan.new_record.clone().unwrap();
        assert_eq!(movement.data["kind"], json!("linen.receive"));
        assert!(plan.stock_effect.is_none());
        assert_eq!(plan.linen_pool, Some(pool(8, 5, 5, 2)));
    }

    #[tokio::test]
    async fn linen_issue_retry_same_key_replays_without_second_write() {
        let mut repository = repo();
        let key = CommandKey::new("records-command-0001").unwrap();
        let command = linen_command(PmsRecordsOperation::LinenIssue, 7);
        let first = pms_records(&actor(true), &key, &command, &mut repository, NOW)
            .await
            .unwrap();
        let stock_id = repository
            .committed
            .as_ref()
            .unwrap()
            .stock_effect
            .clone()
            .unwrap()
            .id;
        let second = pms_records(&actor(true), &key, &command, &mut repository, NOW)
            .await
            .unwrap();
        assert_eq!(second, first);
        assert_eq!(second.id, stock_id);
        assert_eq!(repository.replays, 2);
        assert_eq!(repository.loads, 1);
        assert_eq!(repository.commits, 1);
        let plan = repository.committed.clone().unwrap();
        let updated = plan.item.unwrap();
        assert_eq!(counters(&updated), (3, 11, 2, 0, 4));
        assert_eq!(plan.stock_effect.unwrap().quantity_milli, -2000);
    }
}
