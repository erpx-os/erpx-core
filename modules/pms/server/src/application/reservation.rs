//! Native PMS staff reservation command orchestration.
//!
//! The repository owns only PMS rows under the caller's serializable unit.
//! Current Account/assignment authority is a public port supplied by
//! composition; this use case never mints an actor, Company, permission or
//! staff label. Public booking, payment providers and Finance posting are not
//! part of this slice.
//!
//! `reservation.create` carries the retained application guards in TS
//! order (`application/pms.ts:1829-1843,1937`): the client-currency and
//! campaign checks run before the domain plan, the Finance-party check
//! after it, before commit. All three read the verdicts composition's
//! loader resolves inside the same locked unit
//! ([`PmsReservationFacts::fx_rate_configured`] and siblings); a `false`
//! verdict never passes a guard. The PostgreSQL loader resolves them
//! inside the same locked unit with bound registry probes — company
//! manual USD rate existence for the requested currency,
//! marketing-campaign existence by `(companyId, trimmed code)`, and
//! active-customer validity for every distinct rate/credit `partyId` —
//! and a failed probe fails the load instead of reporting `false`
//! (OC227 §1.1/§5). A verdict stays `false` only when its guard cannot
//! trip (no sent currency, USD, blank campaign, no party-priced rate).
use crate::application::room_board::PmsBoardFuture;
use crate::domain::reservation::{
    PmsReservationActor, PmsReservationCommand, PmsReservationCommandInput,
    PmsReservationCreateInput, PmsReservationFacts, PmsReservationOperation, PmsReservationPlan,
    PmsReservationResult, invalid, plan_reservation_command,
};
use crate::domain::room_board::{PmsPropertyRow, record_not_found};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub trait PmsReservationRepository: Send {
    type Error: From<BusinessError> + Send;
    /// Replay one committed receipt for this exact command key. A mismatched
    /// request hash is an idempotency conflict, never a second write.
    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsReservationCommand,
    ) -> PmsBoardFuture<'a, Option<PmsReservationResult>, Self::Error>;
    /// Lock the property row and load every owner fact this command needs.
    fn load<'a>(
        &'a mut self,
        actor: &'a PmsReservationActor,
        command: &'a PmsReservationCommand,
    ) -> PmsBoardFuture<'a, PmsReservationFacts, Self::Error>;
    /// Persist the planned rows, property version, receipt, audit and outbox
    /// together in the caller's serializable transaction.
    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsReservationActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsReservationPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsReservationResult, Self::Error>;
}

/// Execute one retained staff reservation command as one idempotent owner
/// command.
pub async fn pms_reservation<R>(
    actor: &PmsReservationActor,
    key: &CommandKey,
    command: &PmsReservationCommand,
    repository: &mut R,
    now: i64,
) -> Result<PmsReservationResult, R::Error>
where
    R: PmsReservationRepository,
{
    actor.require_command(command.operation(), now)?;
    let mut normalized = command.clone();
    normalized.normalize();
    normalized.validate()?;
    let request_hash = reservation_request_hash(actor, &normalized)?;
    if let Some(result) = repository.replay(key, &request_hash, &normalized).await? {
        if result.property_id != normalized.property_id
            || result.version < 1
            || result.version != normalized.expected_version + 1
            || (normalized.input.result_id_is_target()
                && normalized
                    .input
                    .reservation_id()
                    .is_some_and(|target| target != result.id))
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "The retained result is unavailable.",
            )
            .into());
        }
        return Ok(result);
    }
    let facts = repository.load(actor, &normalized).await?;
    if facts.property.id != normalized.property_id
        || facts.property.company_id != actor.board.company_id
    {
        return Err(crate::domain::room_board::not_found().into());
    }
    if normalized.input.reservation_id().is_some()
        && facts.reservation.as_ref().is_none_or(|reservation| {
            Some(reservation.id.as_str()) != normalized.input.reservation_id()
        })
    {
        return Err(record_not_found().into());
    }
    if let PmsReservationCommandInput::Create(input) = &normalized.input {
        create_pre_plan_guards(&facts, input)?;
    }
    let plan = plan_reservation_command(actor, key, &facts, &normalized, now)?;
    if matches!(normalized.operation(), PmsReservationOperation::Create) {
        party_guard(&facts)?;
    }
    repository
        .commit(actor, key, &request_hash, plan, now)
        .await
}

/// The property `config.currency` the currency guard compares against:
/// a present non-empty string only. Anything else (absent, mistyped,
/// unparseable config) reads as no configured currency, which never
/// equals a client-sent currency — the retained TS comparison against
/// `config.currency` (`pms.ts:1831-1833`). Malformed pricing still
/// fails closed in the domain plan when no currency is sent.
pub(crate) fn property_currency(property: &PmsPropertyRow) -> Option<String> {
    let config: Value = serde_json::from_str(&property.config_json).ok()?;
    match config.get("currency") {
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => None,
    }
}

/// Retained `reservation.create` pre-plan guards (`pms.ts:1829-1843`),
/// in order: a client-sent `currency` string must equal the property
/// currency, a non-USD property currency needs a configured company
/// manual rate, and a non-blank campaign code must be registered. All
/// verdicts come from the loaded facts; `false` never passes. The
/// static messages drop the TS currency interpolations, per the OC227
/// error table.
fn create_pre_plan_guards(
    facts: &PmsReservationFacts,
    input: &PmsReservationCreateInput,
) -> Result<(), BusinessError> {
    if let Some(sent) = &input.currency
        && property_currency(&facts.property).as_deref() != Some(sent.as_str())
    {
        return Err(BusinessError::invalid(
            "PMS_CURRENCY_SETUP_REQUIRED",
            "The selected currency needs a hotel rate plan and supported ledger/payment accounts before booking.",
        ));
    }
    if let Some(sent) = &input.currency
        && sent != "USD"
        && !facts.fx_rate_configured
    {
        return Err(BusinessError::invalid(
            "MANUAL_RATE_REQUIRED",
            "Confirm a manual USD rate before booking.",
        ));
    }
    if !input.campaign_code.trim().is_empty() && !facts.campaign_registered {
        return Err(BusinessError::invalid(
            "PMS_CAMPAIGN_UNKNOWN",
            "Select a campaign code registered for this company.",
        ));
    }
    Ok(())
}

/// Retained post-plan party guard (`pms.ts:1584-1590`, called after the
/// engine trial): every distinct non-empty rate `partyId` in the
/// snapshot must be an active customer in this company priced in the
/// property currency. No party-priced rate means no check — the
/// vacuously-valid retained case. A selected party-priced rate reaches
/// here only with a bound-valid verdict: the domain plan already
/// refuses it `Unavailable` while the verdict is absent or invalid.
fn party_guard(facts: &PmsReservationFacts) -> Result<(), BusinessError> {
    let has_party_rate = facts.rates.iter().any(|rate| {
        rate.data
            .get("partyId")
            .and_then(Value::as_str)
            .is_some_and(|party| !party.is_empty())
    });
    if has_party_rate && !facts.party_rates_valid {
        return Err(BusinessError::invalid(
            "PMS_PARTY_INVALID",
            "Company/agent must be an active customer in this company",
        ));
    }
    Ok(())
}

/// Stable request fingerprint used by the command receipt. It covers the same
/// actor, Company/branch scope, operation, target property/reservation and
/// bounded input as the retained command receipt. The create fingerprint
/// also binds the reviewed `quote` string and `payment_pending` hold, so a
/// replay under the same key with a changed price or payment state is an
/// idempotency conflict, never a second write. `currency` stays out: it is
/// a guard-only input that is never stored (OC227 §1).
pub fn reservation_request_hash(
    actor: &PmsReservationActor,
    command: &PmsReservationCommand,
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
        #[serde(rename = "reservation.create")]
        Create {
            property_id: &'a str,
            guest_id: Option<&'a str>,
            guest: Option<Guest<'a>>,
            source: &'a str,
            campaign_code: &'a str,
            external_ref: &'a str,
            group_name: &'a str,
            notes: &'a str,
            block_id: &'a str,
            rooms: Vec<Line<'a>>,
            quote: Option<&'a str>,
            payment_pending: bool,
        },
        #[serde(rename = "reservation.change")]
        Change {
            reservation_id: &'a str,
            expected_reservation_version: Option<i64>,
            reason: &'a str,
            notes: Option<&'a str>,
            group_name: Option<&'a str>,
            campaign_code: Option<&'a str>,
            rooms: Vec<Line<'a>>,
        },
        #[serde(rename = "reservation.cancel")]
        Cancel {
            reservation_id: &'a str,
            expected_reservation_version: Option<i64>,
            reason: &'a str,
            fee: i64,
        },
        #[serde(rename = "reservation.no_show")]
        NoShow {
            reservation_id: &'a str,
            expected_reservation_version: Option<i64>,
            reason: &'a str,
            fee: i64,
        },
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Guest<'a> {
        name: &'a str,
        email: &'a str,
        phone: &'a str,
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Line<'a> {
        type_id: &'a str,
        rate_id: &'a str,
        arrival: &'a str,
        departure: &'a str,
        adults: i64,
        child_ages: &'a [i64],
        quantity: i64,
    }
    fn lines<'a>(rooms: &'a [crate::domain::reservation::PmsReservationLine]) -> Vec<Line<'a>> {
        rooms
            .iter()
            .map(|line| Line {
                type_id: &line.type_id,
                rate_id: &line.rate_id,
                arrival: &line.arrival,
                departure: &line.departure,
                adults: line.adults,
                child_ages: &line.child_ages,
                quantity: line.quantity,
            })
            .collect()
    }
    let input = match &command.input {
        PmsReservationCommandInput::Create(input) => Input::Create {
            property_id: &command.property_id,
            guest_id: input.guest_id.as_deref(),
            guest: input.guest.as_ref().map(|guest| Guest {
                name: &guest.name,
                email: &guest.email,
                phone: &guest.phone,
            }),
            source: &input.source,
            campaign_code: &input.campaign_code,
            external_ref: &input.external_ref,
            group_name: &input.group_name,
            notes: &input.notes,
            block_id: &input.block_id,
            rooms: lines(&input.rooms),
            quote: input.quote.as_deref(),
            payment_pending: input.payment_pending,
        },
        PmsReservationCommandInput::Change(input) => Input::Change {
            reservation_id: &input.reservation_id,
            expected_reservation_version: input.expected_reservation_version,
            reason: &input.reason,
            notes: input.notes.as_deref(),
            group_name: input.group_name.as_deref(),
            campaign_code: input.campaign_code.as_deref(),
            rooms: lines(&input.rooms),
        },
        PmsReservationCommandInput::Cancel(input) => Input::Cancel {
            reservation_id: &input.reservation_id,
            expected_reservation_version: input.expected_reservation_version,
            reason: &input.reason,
            fee: input.fee,
        },
        PmsReservationCommandInput::NoShow(input) => Input::NoShow {
            reservation_id: &input.reservation_id,
            expected_reservation_version: input.expected_reservation_version,
            reason: &input.reason,
            fee: input.fee,
        },
    };
    let record_id = command
        .input
        .reservation_id()
        .unwrap_or(&command.property_id);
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
    use crate::domain::reservation::{PmsReservationGuestInput, PmsReservationLine};
    use crate::domain::room_board::{PmsBoardActor, PmsRecord};
    use serde_json::json;

    struct FakeRepository {
        facts: PmsReservationFacts,
        commits: usize,
    }

    impl PmsReservationRepository for FakeRepository {
        type Error = BusinessError;

        fn replay<'a>(
            &'a mut self,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            _command: &'a PmsReservationCommand,
        ) -> PmsBoardFuture<'a, Option<PmsReservationResult>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }

        fn load<'a>(
            &'a mut self,
            _actor: &'a PmsReservationActor,
            _command: &'a PmsReservationCommand,
        ) -> PmsBoardFuture<'a, PmsReservationFacts, Self::Error> {
            Box::pin(async move { Ok(self.facts.clone()) })
        }

        fn commit<'a>(
            &'a mut self,
            _actor: &'a PmsReservationActor,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            plan: PmsReservationPlan,
            _now: i64,
        ) -> PmsBoardFuture<'a, PmsReservationResult, Self::Error> {
            Box::pin(async move {
                self.commits += 1;
                Ok(plan.result)
            })
        }
    }

    fn actor() -> PmsReservationActor {
        PmsReservationActor {
            board: PmsBoardActor {
                user_id: "user".into(),
                company_id: "company".into(),
                branch_id: Some("branch".into()),
                department_id: None,
                permissions: vec!["pms.read".into(), "pms.reservations".into()],
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            assignment_id: "assignment".into(),
            role: "pms_reservation".into(),
            revision: 1,
            assignment_version: 1,
        }
    }

    fn record(id: &str, kind: &str, data: Value) -> PmsRecord {
        PmsRecord {
            id: id.into(),
            kind: kind.into(),
            version: 1,
            updated_at: 1,
            data,
        }
    }

    fn rate(id: &str, party_id: &str) -> PmsRecord {
        record(
            id,
            "rate",
            json!({
                "name": "Standard",
                "typeId": "type-1",
                "from": "2026-11-01",
                "to": "2026-11-30",
                "price": 100000,
                "extraAdult": 0,
                "includedGuests": 2,
                "minNights": 1,
                "maxNights": 30,
                "stopSell": false,
                "closedArrival": false,
                "closedDeparture": false,
                "market": "public",
                "partyId": party_id,
                "package": "",
                "active": true,
                "childBands": [],
                "calendar": []
            }),
        )
    }

    fn facts() -> PmsReservationFacts {
        let property = PmsPropertyRow {
            id: "property".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            name: "Hotel".into(),
            business_date: "2026-11-04".into(),
            state: "open".into(),
            config_json: json!({
                "currency": "THB",
                "taxBps": 0,
                "serviceBps": 0,
                "taxInclusive": false
            })
            .to_string(),
            version: 1,
        };
        let mut facts = PmsReservationFacts::empty(property);
        facts.room_types = vec![record(
            "type-1",
            "room_type",
            json!({"name": "Standard", "capacity": 2}),
        )];
        facts.rooms = vec![record(
            "room-1",
            "room",
            json!({"number": "101", "typeId": "type-1", "active": true}),
        )];
        facts.rates = vec![rate("rate-1", "")];
        facts
    }

    fn create_command() -> PmsReservationCommand {
        PmsReservationCommand {
            operation: PmsReservationOperation::Create,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsReservationCommandInput::Create(PmsReservationCreateInput {
                guest_id: None,
                guest: Some(PmsReservationGuestInput {
                    name: "Guest".into(),
                    email: "guest@example.test".into(),
                    phone: "0800000000".into(),
                }),
                source: "front desk".into(),
                campaign_code: String::new(),
                external_ref: String::new(),
                group_name: String::new(),
                notes: String::new(),
                block_id: String::new(),
                quote: None,
                payment_pending: false,
                currency: None,
                rooms: vec![PmsReservationLine {
                    type_id: "type-1".into(),
                    rate_id: "rate-1".into(),
                    arrival: "2026-11-10".into(),
                    departure: "2026-11-11".into(),
                    adults: 2,
                    child_ages: vec![],
                    quantity: 1,
                }],
            }),
        }
    }

    fn create_input(command: &mut PmsReservationCommand) -> &mut PmsReservationCreateInput {
        match &mut command.input {
            PmsReservationCommandInput::Create(input) => input,
            _ => unreachable!(),
        }
    }

    async fn run(
        facts: PmsReservationFacts,
        command: &PmsReservationCommand,
    ) -> Result<PmsReservationResult, BusinessError> {
        let mut repository = FakeRepository { facts, commits: 0 };
        let key = CommandKey::new("guard-test-0001").unwrap();
        let result = pms_reservation(&actor(), &key, command, &mut repository, 5_000).await;
        assert_eq!(repository.commits, usize::from(result.is_ok()));
        result
    }

    #[tokio::test]
    async fn currency_and_fx_guards_trip_in_ts_order_fail_closed() {
        // Sent currency != property currency: setup code, before FX and campaign.
        let mut command = create_command();
        let input = create_input(&mut command);
        input.currency = Some("USD".into());
        input.campaign_code = "SUMMER".into();
        let error = run(facts(), &command).await.unwrap_err();
        assert_eq!(error.code, "PMS_CURRENCY_SETUP_REQUIRED");
        assert_eq!(error.kind, FailureKind::InvalidInput);

        // Sent == property (non-USD) with the FX verdict false: manual-rate
        // code, still before campaign. A false verdict never passes.
        let mut command = create_command();
        let input = create_input(&mut command);
        input.currency = Some("THB".into());
        input.campaign_code = "SUMMER".into();
        let error = run(facts(), &command).await.unwrap_err();
        assert_eq!(error.code, "MANUAL_RATE_REQUIRED");

        // FX verdict true: the same command now reaches the campaign guard.
        let mut guarded = facts();
        guarded.fx_rate_configured = true;
        let error = run(guarded, &command).await.unwrap_err();
        assert_eq!(error.code, "PMS_CAMPAIGN_UNKNOWN");

        // Registered campaign passes and commits.
        let mut guarded = facts();
        guarded.fx_rate_configured = true;
        guarded.campaign_registered = true;
        assert!(run(guarded, &command).await.is_ok());

        // Absent currency skips both currency guards even with FX false,
        // and a blank campaign never probes registration.
        let mut command = create_command();
        create_input(&mut command).campaign_code = "   ".into();
        assert!(run(facts(), &command).await.is_ok());
    }

    #[tokio::test]
    async fn party_guard_runs_after_plan_only_when_party_rates_exist() {
        // An unselected party-priced rate with a false verdict blocks
        // after a successful plan, before commit.
        let mut guarded = facts();
        guarded.rates.push(rate("rate-2", "party-1"));
        let error = run(guarded.clone(), &create_command()).await.unwrap_err();
        assert_eq!(error.code, "PMS_PARTY_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);

        // Bound-valid verdict passes.
        guarded.party_rates_valid = true;
        assert!(run(guarded, &create_command()).await.is_ok());

        // No party-priced rate: the false verdict is vacuous (TS parity).
        assert!(run(facts(), &create_command()).await.is_ok());
    }

    #[tokio::test]
    async fn party_priced_line_prices_only_with_bound_valid_verdict() {
        // The booked line's own rate is party-priced: without the bound
        // verdict the domain plan refuses it as an unbound Finance
        // party port, before the post-plan guard.
        let mut guarded = facts();
        guarded.rates = vec![rate("rate-1", "party-1")];
        let error = run(guarded.clone(), &create_command()).await.unwrap_err();
        assert_eq!(error.code, "PMS_RESERVATION_FINANCE_PARTY_PORT_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unavailable);

        // Bound-valid verdict: the line prices and commits like any rate.
        guarded.party_rates_valid = true;
        assert!(run(guarded, &create_command()).await.is_ok());
    }

    #[test]
    fn create_fingerprint_binds_quote_and_payment_pending_not_currency() {
        let actor = actor();
        let base = reservation_request_hash(&actor, &create_command()).unwrap();

        let mut quoted = create_command();
        create_input(&mut quoted).quote = Some("{\"total\":500}".into());
        let quoted_hash = reservation_request_hash(&actor, &quoted).unwrap();
        assert_ne!(base, quoted_hash);

        let mut pending = create_command();
        create_input(&mut pending).payment_pending = true;
        assert_ne!(base, reservation_request_hash(&actor, &pending).unwrap());

        let mut currency = create_command();
        create_input(&mut currency).currency = Some("THB".into());
        assert_eq!(base, reservation_request_hash(&actor, &currency).unwrap());
    }
}
