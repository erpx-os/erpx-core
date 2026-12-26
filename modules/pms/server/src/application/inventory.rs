//! Native PMS inventory configuration orchestration.
//!
//! The repository owns only PMS rows under the caller's serializable
//! unit. Current Account/assignment authority is supplied by
//! composition; this use case never mints an actor, Company,
//! permission or staff label. The retained application-level party and
//! item scope reads (`PMS_PARTY_INVALID`, `PMS_ITEM_SCOPE`) are not
//! owner facts and stay composition duties around this use case.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::inventory::{
    PmsInventoryActor, PmsInventoryCommand, PmsInventoryFacts, PmsInventoryInput, PmsInventoryPlan,
    PmsInventoryResult, invalid, plan_inventory,
};
use crate::domain::room_board::{not_found, record_not_found};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sha2::{Digest, Sha256};

pub trait PmsInventoryRepository: Send {
    type Error: From<BusinessError> + Send;
    /// Replay one committed receipt for this exact command key. A mismatched
    /// request hash is an idempotency conflict, never a second write.
    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsInventoryCommand,
    ) -> PmsBoardFuture<'a, Option<PmsInventoryResult>, Self::Error>;
    /// Lock the property row and load every owner fact this command needs.
    fn load<'a>(
        &'a mut self,
        actor: &'a PmsInventoryActor,
        command: &'a PmsInventoryCommand,
    ) -> PmsBoardFuture<'a, PmsInventoryFacts, Self::Error>;
    /// Persist the planned rows, property version, receipt, audit and
    /// outbox together in the caller's serializable transaction.
    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsInventoryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsInventoryPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsInventoryResult, Self::Error>;
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "The retained result is unavailable.",
    )
}

/// Execute one retained inventory configuration command as one
/// idempotent owner command.
pub async fn pms_inventory<R>(
    actor: &PmsInventoryActor,
    key: &CommandKey,
    command: &PmsInventoryCommand,
    repository: &mut R,
    now: i64,
) -> Result<PmsInventoryResult, R::Error>
where
    R: PmsInventoryRepository,
{
    actor.require_command(command.operation(), now)?;
    let mut normalized = command.clone();
    normalized.normalize();
    normalized.validate()?;
    let request_hash = inventory_request_hash(actor, &normalized)?;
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
    let names_record = match &normalized.input {
        PmsInventoryInput::RateSave(input) => {
            if facts.room_type.is_none() {
                return Err(record_not_found().into());
            }
            input.id.is_some()
        }
        PmsInventoryInput::RateCalendar(_) => true,
        PmsInventoryInput::ItemSave(input) => input.id.is_some(),
    };
    let loaded = match &normalized.input {
        PmsInventoryInput::RateSave(_) => facts.rate.is_some(),
        PmsInventoryInput::RateCalendar(_) => facts.rate.is_some(),
        PmsInventoryInput::ItemSave(_) => facts.item.is_some(),
    };
    if names_record && !loaded {
        return Err(record_not_found().into());
    }
    let plan = plan_inventory(actor, key, &facts, &normalized, now)?;
    repository
        .commit(actor, key, &request_hash, plan, now)
        .await
}

/// Stable request fingerprint used by the command receipt. It covers the
/// same actor, Company/branch scope, operation, target property/record
/// and bounded input as the retained receipt.
pub fn inventory_request_hash(
    actor: &PmsInventoryActor,
    command: &PmsInventoryCommand,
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
    #[serde(rename_all = "camelCase", tag = "opKind")]
    enum Input<'a> {
        #[serde(rename = "rate.save")]
        RateSave {
            id: Option<&'a str>,
            name: &'a str,
            type_id: &'a str,
            from: &'a str,
            to: &'a str,
            price: i64,
            extra_adult: i64,
            child_bands: Option<Vec<ChildBand>>,
            collection: Option<Collection<'a>>,
            included_guests: i64,
            min_nights: i64,
            max_nights: i64,
            stop_sell: bool,
            closed_arrival: bool,
            closed_departure: bool,
            market: &'a str,
            party_id: &'a str,
            package: &'a str,
            active: bool,
        },
        #[serde(rename = "rate.calendar")]
        RateCalendar {
            id: &'a str,
            from: &'a str,
            to: &'a str,
            price: i64,
            stop_sell: bool,
            closed_arrival: bool,
            closed_departure: bool,
        },
        #[serde(rename = "item.save")]
        ItemSave {
            id: Option<&'a str>,
            name: &'a str,
            kind: &'a str,
            product_id: &'a str,
            warehouse_id: &'a str,
            price: i64,
        },
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct ChildBand {
        min_age: i64,
        max_age: i64,
        price: i64,
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Collection<'a> {
        method: &'a str,
        deposit_percent: Option<i64>,
        changes_allowed: Option<bool>,
        cancellations_allowed: Option<bool>,
        cancellation_days: Option<i64>,
        cancellation_time: Option<&'a str>,
        cancellation_fee_percent: Option<i64>,
    }
    let input = match &command.input {
        PmsInventoryInput::RateSave(input) => Input::RateSave {
            id: input.id.as_deref(),
            name: &input.name,
            type_id: &input.type_id,
            from: &input.from,
            to: &input.to,
            price: input.price,
            extra_adult: input.extra_adult,
            child_bands: input.child_bands.as_ref().map(|bands| {
                bands
                    .iter()
                    .map(|band| ChildBand {
                        min_age: band.min_age,
                        max_age: band.max_age,
                        price: band.price,
                    })
                    .collect()
            }),
            collection: input.collection.as_ref().map(|policy| Collection {
                method: policy.method.as_str(),
                deposit_percent: policy.deposit_percent,
                changes_allowed: policy.changes_allowed,
                cancellations_allowed: policy.cancellations_allowed,
                cancellation_days: policy.cancellation_days,
                cancellation_time: policy.cancellation_time.as_deref(),
                cancellation_fee_percent: policy.cancellation_fee_percent,
            }),
            included_guests: input.included_guests,
            min_nights: input.min_nights,
            max_nights: input.max_nights,
            stop_sell: input.stop_sell,
            closed_arrival: input.closed_arrival,
            closed_departure: input.closed_departure,
            market: input.market.as_str(),
            party_id: &input.party_id,
            package: &input.package,
            active: input.active,
        },
        PmsInventoryInput::RateCalendar(input) => Input::RateCalendar {
            id: &input.id,
            from: &input.from,
            to: &input.to,
            price: input.price,
            stop_sell: input.stop_sell,
            closed_arrival: input.closed_arrival,
            closed_departure: input.closed_departure,
        },
        PmsInventoryInput::ItemSave(input) => Input::ItemSave {
            id: input.id.as_deref(),
            name: &input.name,
            kind: input.kind.as_str(),
            product_id: &input.product_id,
            warehouse_id: &input.warehouse_id,
            price: input.price,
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
    use crate::domain::inventory::{
        PmsInventoryOperation, PmsItemKind, PmsItemSaveInput, PmsRateCalendarInput, PmsRateMarket,
        PmsRateSaveInput,
    };
    use crate::domain::room_board::{PmsBoardActor, PmsPropertyRow};
    use serde_json::json;

    const NOW: i64 = 5_000;

    fn actor() -> PmsInventoryActor {
        PmsInventoryActor {
            board: PmsBoardActor {
                user_id: "manager".into(),
                company_id: "company".into(),
                branch_id: Some("north".into()),
                department_id: None,
                permissions: vec!["pms.read".into(), "pms.configure".into()],
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            assignment_id: "assignment".into(),
            role: "manager".into(),
            revision: 1,
            assignment_version: 1,
        }
    }

    fn command() -> PmsInventoryCommand {
        PmsInventoryCommand {
            operation: PmsInventoryOperation::RateCalendar,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsInventoryInput::RateCalendar(PmsRateCalendarInput {
                id: "rate-1".into(),
                from: "2026-12-25".into(),
                to: "2026-12-26".into(),
                price: 15000,
                stop_sell: true,
                closed_arrival: false,
                closed_departure: true,
            }),
        }
    }

    struct FakeRepository {
        replayed: Option<PmsInventoryResult>,
        facts: Option<PmsInventoryFacts>,
        loads: usize,
        commits: usize,
    }

    impl PmsInventoryRepository for FakeRepository {
        type Error = BusinessError;

        fn replay<'a>(
            &'a mut self,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            _command: &'a PmsInventoryCommand,
        ) -> PmsBoardFuture<'a, Option<PmsInventoryResult>, Self::Error> {
            Box::pin(async move { Ok(self.replayed.clone()) })
        }

        fn load<'a>(
            &'a mut self,
            _actor: &'a PmsInventoryActor,
            _command: &'a PmsInventoryCommand,
        ) -> PmsBoardFuture<'a, PmsInventoryFacts, Self::Error> {
            Box::pin(async move {
                self.loads += 1;
                Ok(self.facts.clone().unwrap())
            })
        }

        fn commit<'a>(
            &'a mut self,
            _actor: &'a PmsInventoryActor,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            plan: PmsInventoryPlan,
            _now: i64,
        ) -> PmsBoardFuture<'a, PmsInventoryResult, Self::Error> {
            Box::pin(async move {
                self.commits += 1;
                Ok(plan.result)
            })
        }
    }

    fn facts() -> PmsInventoryFacts {
        PmsInventoryFacts {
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
            room_type: None,
            rate: Some(crate::domain::room_board::PmsRecord {
                id: "rate-1".into(),
                kind: "rate".into(),
                version: 1,
                updated_at: 1,
                data: json!({ "name": "Rate", "typeId": "type-1",
                    "from": "2026-09-01", "to": "2026-12-31", "price": 10000 }),
            }),
            item: None,
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("inventory-command-01").unwrap()
    }

    #[tokio::test]
    async fn executes_load_then_commit() {
        let mut repository = FakeRepository {
            replayed: None,
            facts: Some(facts()),
            loads: 0,
            commits: 0,
        };
        let result = pms_inventory(&actor(), &key(), &command(), &mut repository, NOW)
            .await
            .unwrap();
        assert_eq!(result.id, "rate-1");
        assert_eq!(repository.loads, 1);
        assert_eq!(repository.commits, 1);
    }

    #[tokio::test]
    async fn replays_without_load_or_commit() {
        let mut repository = FakeRepository {
            replayed: Some(PmsInventoryResult {
                id: "rate-9".into(),
                property_id: "property".into(),
                version: 2,
            }),
            facts: None,
            loads: 0,
            commits: 0,
        };
        let result = pms_inventory(&actor(), &key(), &command(), &mut repository, NOW)
            .await
            .unwrap();
        assert_eq!(result.id, "rate-9");
        assert_eq!(repository.loads, 0);
        assert_eq!(repository.commits, 0);
    }

    #[test]
    fn hash_covers_input() {
        let actor = actor();
        let first = inventory_request_hash(&actor, &command()).unwrap();
        let mut other = command();
        other.operation = PmsInventoryOperation::ItemSave;
        other.input = PmsInventoryInput::ItemSave(PmsItemSaveInput {
            id: None,
            name: "Water".into(),
            kind: PmsItemKind::Minibar,
            product_id: "prod-1".into(),
            warehouse_id: "wh-1".into(),
            price: 1000,
        });
        assert_ne!(first, inventory_request_hash(&actor, &other).unwrap());
        assert_eq!(first, inventory_request_hash(&actor, &command()).unwrap());
        let mut rate_other = command();
        rate_other.operation = PmsInventoryOperation::RateSave;
        rate_other.input = PmsInventoryInput::RateSave(Box::new(PmsRateSaveInput {
            id: None,
            name: "Rate".into(),
            type_id: "type-1".into(),
            from: "2026-09-01".into(),
            to: "2026-12-31".into(),
            price: 10000,
            extra_adult: 0,
            child_bands: None,
            collection: None,
            included_guests: 2,
            min_nights: 1,
            max_nights: 365,
            stop_sell: false,
            closed_arrival: false,
            closed_departure: false,
            market: PmsRateMarket::Public,
            party_id: String::new(),
            package: String::new(),
            active: true,
        }));
        assert_ne!(first, inventory_request_hash(&actor, &rate_other).unwrap());
    }
}
