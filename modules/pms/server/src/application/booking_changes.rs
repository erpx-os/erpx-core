//! Native PMS booking-change refund leg.
//!
//! Retained TS `apply` (`pms-booking-changes.ts:460-474`): for each proposal
//! item the online refund (`item.refund - item.manualRefund`) is allocated
//! across the stay's online receipt sources in order and each source leg is
//! requested through `requestBookingRefund`. This module is that leg over the
//! native refund application (`application::refund`):
//! [`plan_booking_change_refund_legs`] allocates in source order,
//! [`request_booking_change_refunds`] delegates each leg to
//! [`request_refund`], and the `*_with_poster` composition entry points post
//! the declarative Finance effects through [`PmsRefundEffectsPoster`] on the
//! caller's connection before commit, so a poster failure rolls back the PMS
//! writes. The request leg itself moves no Finance money (it only reserves
//! the traced receipt; liability is recorded at independent approval in
//! [`approve_booking_change_refund`] and settled at provider settlement in
//! [`settle_booking_change_refunds`]), so its poster call carries empty
//! effects; approval and settlement post their real effects. Until
//! composition binds a poster, `UnavailablePmsRefundEffectsPoster` fails
//! closed on any nonempty effects instead of dropping them.
//!
//! The guest confirm / change settlement producers in `application::booking`
//! keep their snapshot-diff persistence and reserve on the locked snapshot
//! through `request_booking_refund`; their per-leg amount uses the same
//! [`booking_change_refund_leg_amount`] allocation rule.
use crate::application::refund::{
    PmsRefundEffectsOut, PmsRefundEffectsPoster, PmsRefundMail, PmsRefundOutcome,
    PmsRefundProperty, PmsRefundProvider, PmsRefundPurchaseGuard, PmsRefundRepository,
    approve_refund, request_refund, settle_refund,
};
use crate::domain::refund::{PmsRefundResult, PmsRefundSelection, conflict};
use crate::domain::room_board::PmsBoardActor;
use erpx_platform_shared_server::public::BusinessError;

/// One online receipt source that can fund a booking-change refund leg:
/// the retained `readPmsBookingRefundRequests2` row reduced to what this
/// leg may still take from it (`available_minor` is
/// `min(amount_minor - refunded, traced_on_snapshot)` when the caller
/// holds a snapshot, or the payment-remaining source amount when the
/// refund repository re-validates against its own allocation rows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsBookingChangeRefundSourceFacts {
    pub payment_id: String,
    pub entry_id: String,
    pub available_minor: i64,
}

/// One proposal item's online refund portion (`item.refund -
/// item.manualRefund`, computed by the caller exactly as retained).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsBookingChangeRefundItemFacts {
    pub stay_id: String,
    pub refund_minor: i64,
    pub sources: Vec<PmsBookingChangeRefundSourceFacts>,
}

/// One allocated source leg of a booking-change refund.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsBookingChangeRefundLeg {
    pub stay_id: String,
    pub payment_id: String,
    pub entry_id: String,
    pub amount_minor: i64,
}

/// Retained per-source allocation: take the smaller of what the item still
/// owes and what this source can still fund.
pub fn booking_change_refund_leg_amount(remaining_minor: i64, available_minor: i64) -> i64 {
    remaining_minor.min(available_minor)
}

fn funding_changed() -> BusinessError {
    conflict(
        "PMS_REFUND_FUNDING_CHANGED",
        "Original refund sources changed",
    )
}

/// Allocate each item's online refund across its sources in order, exactly
/// as retained `apply` does. A remainder no source can fund is the retained
/// `PMS_REFUND_FUNDING_CHANGED` conflict.
pub fn plan_booking_change_refund_legs(
    items: &[PmsBookingChangeRefundItemFacts],
) -> Result<Vec<PmsBookingChangeRefundLeg>, BusinessError> {
    let mut legs = Vec::new();
    for item in items {
        let mut remaining = item.refund_minor;
        if remaining == 0 {
            continue;
        }
        for source in &item.sources {
            let amount = booking_change_refund_leg_amount(remaining, source.available_minor);
            if amount > 0 {
                legs.push(PmsBookingChangeRefundLeg {
                    stay_id: item.stay_id.clone(),
                    payment_id: source.payment_id.clone(),
                    entry_id: source.entry_id.clone(),
                    amount_minor: amount,
                });
                remaining -= amount;
            }
        }
        if remaining != 0 {
            return Err(funding_changed());
        }
    }
    Ok(legs)
}

/// Request one native refund per planned leg. The request id derives
/// deterministically from `id_seed` (the booking-change idempotency key or
/// proposal id supplied by composition) and the leg position, so a replayed
/// change replays through `request_refund`'s prior-row branch instead of
/// reserving the same source twice.
pub async fn request_booking_change_refunds<R>(
    repository: &mut R,
    property_id: &str,
    legs: &[PmsBookingChangeRefundLeg],
    reason: &str,
    requested_by: &str,
    id_seed: &str,
    now: i64,
) -> Result<Vec<PmsRefundResult>, R::Error>
where
    R: PmsRefundRepository,
{
    let mut results = Vec::with_capacity(legs.len());
    for (index, leg) in legs.iter().enumerate() {
        let wanted = [PmsRefundSelection {
            stay_id: leg.stay_id.clone(),
            amount: leg.amount_minor,
        }];
        let request_id = format!("{id_seed}-refund-{index}");
        results.push(
            request_refund(
                repository,
                &leg.payment_id,
                property_id,
                &wanted,
                reason,
                requested_by,
                &request_id,
                now,
            )
            .await?,
        );
    }
    Ok(results)
}

/// Composition entry point: request every leg, then post its (empty)
/// Finance effects through the bound poster on the caller's connection.
/// The request leg produces no postings or documents (retained TS no-op
/// loops), so a fail-closed default poster accepts it; a bound poster
/// failure aborts before commit.
#[allow(clippy::too_many_arguments)]
pub async fn request_booking_change_refunds_with_poster<R, E>(
    repository: &mut R,
    poster: &mut E,
    connection: &mut sqlx::PgConnection,
    actor: &PmsBoardActor,
    property: &PmsRefundProperty,
    legs: &[PmsBookingChangeRefundLeg],
    reason: &str,
    requested_by: &str,
    id_seed: &str,
    now: i64,
) -> Result<Vec<PmsRefundResult>, R::Error>
where
    R: PmsRefundRepository,
    E: PmsRefundEffectsPoster,
{
    let results = request_booking_change_refunds(
        repository,
        &property.id,
        legs,
        reason,
        requested_by,
        id_seed,
        now,
    )
    .await?;
    let empty = PmsRefundEffectsOut::default();
    for _ in &results {
        poster
            .post_effects(connection, actor, property, &empty, &[])
            .await
            .map_err(R::Error::from)?;
    }
    Ok(results)
}

/// Independently approve one booking-change refund request. The requester
/// recorded by the change flow (guest self-service or the staff actor) must
/// differ from the approver under the retained `samePerson` gate inside
/// `approve_refund`; `person_ids` is the approver's IAM linked-person
/// snapshot.
pub async fn approve_booking_change_refund<R, G>(
    repository: &mut R,
    guard: &G,
    actor: &PmsBoardActor,
    person_ids: &[String],
    id: &str,
    now: i64,
) -> Result<PmsRefundOutcome, R::Error>
where
    R: PmsRefundRepository,
    G: PmsRefundPurchaseGuard,
{
    approve_refund(repository, guard, actor, person_ids, id, now).await
}

/// Composition entry point: approve, then post the liability effects
/// through the bound poster on the caller's connection before commit.
/// With the fail-closed default poster the nonempty liability effects are
/// refused (`PMS_REFUND_UNAVAILABLE`), never silently dropped.
#[allow(clippy::too_many_arguments)]
pub async fn approve_booking_change_refund_with_poster<R, G, E>(
    repository: &mut R,
    guard: &G,
    poster: &mut E,
    connection: &mut sqlx::PgConnection,
    actor: &PmsBoardActor,
    person_ids: &[String],
    property: &PmsRefundProperty,
    guest_account_ids: &[String],
    id: &str,
    now: i64,
) -> Result<PmsRefundOutcome, R::Error>
where
    R: PmsRefundRepository,
    G: PmsRefundPurchaseGuard,
    E: PmsRefundEffectsPoster,
{
    let outcome = approve_refund(repository, guard, actor, person_ids, id, now).await?;
    poster
        .post_effects(
            connection,
            actor,
            property,
            &outcome.effects,
            guest_account_ids,
        )
        .await
        .map_err(R::Error::from)?;
    Ok(outcome)
}

/// Settle approved booking-change refund requests through the verified
/// provider port (see `settle_refund` for the retained order and gates).
pub async fn settle_booking_change_refunds<R, P, M, G>(
    repository: &mut R,
    provider: &P,
    purchase: &G,
    mail: &M,
    request_id: &str,
    now: i64,
) -> Result<Vec<PmsRefundOutcome>, R::Error>
where
    R: PmsRefundRepository,
    P: PmsRefundProvider,
    M: PmsRefundMail,
    G: PmsRefundPurchaseGuard,
{
    settle_refund(repository, provider, purchase, mail, request_id, now).await
}

/// Composition entry point: settle, then post each outcome's effects
/// (settlement posting and refund document) through the bound poster on
/// the caller's connection before commit.
#[allow(clippy::too_many_arguments)]
pub async fn settle_booking_change_refunds_with_poster<R, P, M, G, E>(
    repository: &mut R,
    provider: &P,
    purchase: &G,
    mail: &M,
    poster: &mut E,
    connection: &mut sqlx::PgConnection,
    actor: &PmsBoardActor,
    property: &PmsRefundProperty,
    guest_account_ids: &[String],
    request_id: &str,
    now: i64,
) -> Result<Vec<PmsRefundOutcome>, R::Error>
where
    R: PmsRefundRepository,
    P: PmsRefundProvider,
    M: PmsRefundMail,
    G: PmsRefundPurchaseGuard,
    E: PmsRefundEffectsPoster,
{
    let outcomes = settle_refund(repository, provider, purchase, mail, request_id, now).await?;
    for outcome in &outcomes {
        poster
            .post_effects(
                connection,
                actor,
                property,
                &outcome.effects,
                guest_account_ids,
            )
            .await
            .map_err(R::Error::from)?;
    }
    Ok(outcomes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::refund::{
        UnavailablePmsRefundMail, UnavailablePmsRefundProvider, unavailable_poster_outcome,
    };
    use crate::application::room_board::PmsBoardFuture;
    use crate::domain::refund::{
        PmsRefundFinanceRow, PmsRefundPart, PmsRefundPayment, PmsRefundPrior, PmsRefundRequest,
        PmsRefundRequestContext, PmsRefundSource, parts_json,
    };
    use crate::domain::room_board::PmsRecord;
    use serde_json::json;

    #[derive(Default)]
    struct Fake {
        payment: Option<PmsRefundPayment>,
        locked: Option<PmsRefundRequest>,
        target: Option<(String, String)>,
        property: Option<PmsRefundProperty>,
        sources: Vec<PmsRefundSource>,
        refundable: Vec<PmsRefundRequest>,
        account: Option<PmsRecord>,
        saves: usize,
        entries: usize,
        inserted: Vec<(String, i64)>,
    }

    impl PmsRefundRepository for Fake {
        type Error = BusinessError;

        fn payment<'a>(
            &'a mut self,
            _id: &'a str,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsRefundPayment>, Self::Error> {
            let v = self.payment.clone();
            Box::pin(async move { Ok(v) })
        }
        fn payment_by_id<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsRefundPayment>, Self::Error> {
            let v = self.payment.clone();
            Box::pin(async move { Ok(v) })
        }
        fn request<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsRefundRequest>, Self::Error> {
            Box::pin(async { Ok(None) })
        }
        fn locked_request<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsRefundRequest>, Self::Error> {
            let v = self.locked.clone();
            Box::pin(async move { Ok(v) })
        }
        fn payment_status_for_update<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
            Box::pin(async { Ok(None) })
        }
        fn request_with_payment_context<'a>(
            &'a mut self,
            _id: &'a str,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsRefundRequestContext>, Self::Error> {
            Box::pin(async { Ok(None) })
        }
        fn sources<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, Vec<PmsRefundSource>, Self::Error> {
            let v = self.sources.clone();
            Box::pin(async move { Ok(v) })
        }
        fn previous<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, Vec<PmsRefundPrior>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn account<'a>(
            &'a mut self,
            _p: &'a str,
            _a: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsRecord>, Self::Error> {
            let v = self.account.clone();
            Box::pin(async move { Ok(v) })
        }
        fn property<'a>(
            &'a mut self,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsRefundProperty>, Self::Error> {
            let v = self.property.clone();
            Box::pin(async move { Ok(v) })
        }
        fn save_account<'a>(
            &'a mut self,
            _a: &'a PmsRecord,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.saves += 1;
            Box::pin(async { Ok(()) })
        }
        fn insert_entry<'a>(
            &'a mut self,
            _p: &'a str,
            _e: &'a PmsRecord,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.entries += 1;
            Box::pin(async { Ok(()) })
        }
        fn insert_request<'a>(
            &'a mut self,
            request: &'a PmsRefundRequest,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.inserted
                .push((request.id.clone(), request.amount_minor));
            Box::pin(async { Ok(()) })
        }
        fn mark_payment_refund<'a>(
            &'a mut self,
            _id: &'a str,
            _s: &'a str,
            _ra: Option<i64>,
            _ab: Option<&'a str>,
            _rf: Option<&'a str>,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn update_request<'a>(
            &'a mut self,
            _id: &'a str,
            _s: &'a str,
            _ab: Option<&'a str>,
            _pid: Option<&'a str>,
            _le: Option<&'a str>,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn insert_attempt<'a>(
            &'a mut self,
            _id: &'a str,
            _g: i64,
            _p: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn bind_provider_refund<'a>(
            &'a mut self,
            _r: &'a str,
            _p: &'a str,
            _pid: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn finance_rows<'a>(
            &'a mut self,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Vec<PmsRefundFinanceRow>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn refundable_requests<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, Vec<PmsRefundRequest>, Self::Error> {
            let v = self.refundable.clone();
            Box::pin(async move { Ok(v) })
        }
        fn approval_target<'a>(
            &'a mut self,
            _id: &'a str,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Option<(String, String)>, Self::Error> {
            let v = self.target.clone();
            Box::pin(async move { Ok(v) })
        }
        fn recovery_payment<'a>(
            &'a mut self,
            _id: &'a str,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsRefundPayment>, Self::Error> {
            Box::pin(async { Ok(None) })
        }
        fn stay_account<'a>(
            &'a mut self,
            _p: &'a str,
            _r: &'a str,
        ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
            Box::pin(async { Ok(None) })
        }
        fn receipt_entry<'a>(
            &'a mut self,
            _p: &'a str,
            _pay: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsRecord>, Self::Error> {
            Box::pin(async { Ok(None) })
        }
        fn unallocated_receipt_entry<'a>(
            &'a mut self,
            _p: &'a str,
            _pay: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsRecord>, Self::Error> {
            Box::pin(async { Ok(None) })
        }
        fn mark_receipt_recovered<'a>(
            &'a mut self,
            _id: &'a str,
            _pi: &'a str,
            _at: i64,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn append_reservation_history<'a>(
            &'a mut self,
            _p: &'a str,
            _r: &'a str,
            _a: &'a str,
            _act: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn write_context<'a>(&'a mut self) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
    }

    struct AllowGuard;
    impl PmsRefundPurchaseGuard for AllowGuard {
        fn require_settle_existing<'a>(
            &'a self,
            _p: &'a str,
            _perm: Option<&'a str>,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), BusinessError> {
            Box::pin(async { Ok(()) })
        }
    }

    fn actor() -> PmsBoardActor {
        PmsBoardActor {
            user_id: "manager-1".into(),
            company_id: "co-1".into(),
            branch_id: None,
            department_id: None,
            permissions: vec!["pms.read".into(), "pms.approve".into()],
            modules: vec!["pms".into()],
            expires_at: i64::MAX,
        }
    }

    fn payment() -> PmsRefundPayment {
        PmsRefundPayment {
            id: "pay-1".into(),
            property_id: "prop-1".into(),
            reservation_id: "res-1".into(),
            company_id: "co-1".into(),
            holding_slug: "acme".into(),
            account_id: "acct-1".into(),
            livemode: false,
            amount_minor: 5000,
            currency: "THB".into(),
            status: "confirmed".into(),
            checkout_id: Some("cs-1".into()),
            checkout_url: None,
            expires_at: 2,
            refund_state: None,
            clearing_account: Some("edc-1".into()),
            methods_json: "[\"card\"]".into(),
            created_at: 1,
            provider_succeeded_at: None,
        }
    }

    fn part() -> PmsRefundPart {
        PmsRefundPart {
            stay_id: "stay-1".into(),
            guest_account_id: "ga-1".into(),
            entry_id: "entry-1".into(),
            amount: 2000,
        }
    }

    fn request_row(state: &str) -> PmsRefundRequest {
        PmsRefundRequest {
            id: "req-1".into(),
            payment_id: "pay-1".into(),
            amount_minor: 2000,
            allocations_json: parts_json(&[part()]).unwrap(),
            reason: "Guest booking revision".into(),
            requested_by: "cashier-1".into(),
            approved_by: None,
            provider_id: Some("re-1".into()),
            state: state.into(),
            generation: 0,
            legacy_review: false,
        }
    }

    fn property() -> PmsRefundProperty {
        PmsRefundProperty {
            id: "prop-1".into(),
            company_id: "co-1".into(),
            branch_id: "branch-1".into(),
            business_date: "2026-12-11".into(),
            config_json: r#"{"onlineAccounting":{"approvedBy":"finance"}}"#.into(),
        }
    }

    fn guest_account(refund_reserved: i64, holds: serde_json::Value) -> PmsRecord {
        PmsRecord {
            id: "ga-1".into(),
            kind: "guest_account".into(),
            version: 3,
            updated_at: 0,
            data: json!({
                "state": "open", "due": 0, "advance": 5000, "advanceTax": 350,
                "deposit": 0, "refundReserved": refund_reserved, "depositRefundReserved": 0,
                "refundHolds": holds,
            }),
        }
    }

    fn approve_fake() -> Fake {
        Fake {
            payment: Some(payment()),
            locked: Some(request_row("requested")),
            target: Some(("req-1".into(), "prop-1".into())),
            property: Some(property()),
            account: Some(guest_account(
                2000,
                json!([{"entryId": "entry-1", "amount": 2000, "pocket": "advance"}]),
            )),
            ..Fake::default()
        }
    }

    fn source_facts(
        payment_id: &str,
        entry_id: &str,
        available_minor: i64,
    ) -> PmsBookingChangeRefundSourceFacts {
        PmsBookingChangeRefundSourceFacts {
            payment_id: payment_id.into(),
            entry_id: entry_id.into(),
            available_minor,
        }
    }

    #[test]
    fn plan_allocates_across_sources_in_order() {
        let items = [PmsBookingChangeRefundItemFacts {
            stay_id: "stay-1".into(),
            refund_minor: 3500,
            sources: vec![
                source_facts("pay-1", "entry-1", 2000),
                source_facts("pay-2", "entry-2", 2000),
            ],
        }];
        let legs = plan_booking_change_refund_legs(&items).unwrap();
        assert_eq!(legs.len(), 2);
        assert_eq!(legs[0].amount_minor, 2000);
        assert_eq!(legs[0].payment_id, "pay-1");
        assert_eq!(legs[1].amount_minor, 1500);
        assert_eq!(legs[1].stay_id, "stay-1");
        assert_eq!(booking_change_refund_leg_amount(3500, 2000), 2000);
    }

    #[test]
    fn plan_rejects_unfunded_remainder() {
        let items = [PmsBookingChangeRefundItemFacts {
            stay_id: "stay-1".into(),
            refund_minor: 5000,
            sources: vec![source_facts("pay-1", "entry-1", 2000)],
        }];
        let error = plan_booking_change_refund_legs(&items).unwrap_err();
        assert_eq!(error.code, "PMS_REFUND_FUNDING_CHANGED");
    }

    #[tokio::test]
    async fn request_leg_requests_each_planned_leg() {
        let items = [PmsBookingChangeRefundItemFacts {
            stay_id: "stay-1".into(),
            refund_minor: 2000,
            sources: vec![source_facts("pay-1", "entry-1", 5000)],
        }];
        let legs = plan_booking_change_refund_legs(&items).unwrap();
        let mut repo = Fake {
            payment: Some(payment()),
            sources: vec![PmsRefundSource {
                stay_id: "stay-1".into(),
                guest_account_id: "ga-1".into(),
                entry_id: "entry-1".into(),
                amount_minor: 5000,
            }],
            account: Some(guest_account(0, json!([]))),
            ..Fake::default()
        };
        let results = request_booking_change_refunds(
            &mut repo,
            "prop-1",
            &legs,
            "Guest booking revision",
            "guest:self-service",
            "change-key-1",
            20,
        )
        .await
        .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, "change-key-1-refund-0");
        assert_eq!(results[0].state, "requested");
        assert_eq!(results[0].amount_minor, Some(2000));
        assert_eq!(
            repo.inserted,
            vec![("change-key-1-refund-0".to_owned(), 2000)]
        );
        assert_eq!(repo.saves, 1);
        // The request leg produces no Finance effects: the fail-closed
        // default poster accepts the empty outcome it would be handed.
        unavailable_poster_outcome(&PmsRefundEffectsOut::default()).unwrap();
    }

    #[tokio::test]
    async fn request_leg_missing_payment_folds_to_not_available() {
        let legs = [PmsBookingChangeRefundLeg {
            stay_id: "stay-1".into(),
            payment_id: "pay-1".into(),
            entry_id: "entry-1".into(),
            amount_minor: 2000,
        }];
        let mut repo = Fake::default();
        let error = request_booking_change_refunds(
            &mut repo,
            "prop-1",
            &legs,
            "Guest booking revision",
            "guest:self-service",
            "change-key-1",
            20,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_REFUND_NOT_AVAILABLE");
        assert!(repo.inserted.is_empty());
    }

    #[tokio::test]
    async fn approve_leg_rejects_self_approval() {
        let mut repo = approve_fake();
        let error = approve_booking_change_refund(
            &mut repo,
            &AllowGuard,
            &actor(),
            &["cashier-1".into()],
            "req-1",
            20,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_INDEPENDENT_REFUND_APPROVAL");
        assert_eq!(repo.saves, 0);
        assert_eq!(repo.entries, 0);
    }

    #[tokio::test]
    async fn approve_leg_rejects_missing_target() {
        let mut repo = approve_fake();
        repo.target = None;
        let error =
            approve_booking_change_refund(&mut repo, &AllowGuard, &actor(), &[], "req-1", 20)
                .await
                .unwrap_err();
        assert_eq!(error.code, "PMS_REFUND_NOT_REQUESTED");
    }

    #[tokio::test]
    async fn approve_leg_effects_fail_closed_without_poster() {
        let mut repo = approve_fake();
        let outcome =
            approve_booking_change_refund(&mut repo, &AllowGuard, &actor(), &[], "req-1", 20)
                .await
                .unwrap();
        assert_eq!(outcome.result.state, "approved");
        assert_eq!(outcome.effects.postings.len(), 2);
        // `UnavailablePmsRefundEffectsPoster` delegates to this outcome and
        // must refuse the nonempty liability effects, not drop them.
        assert_eq!(
            unavailable_poster_outcome(&outcome.effects)
                .unwrap_err()
                .code,
            "PMS_REFUND_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn settle_leg_rejects_missing_provider_checkout() {
        let mut repo = Fake {
            payment: Some(payment()),
            property: Some(property()),
            refundable: vec![request_row("approved")],
            ..Fake::default()
        };
        repo.payment.as_mut().unwrap().checkout_id = None;
        let error = settle_booking_change_refunds(
            &mut repo,
            &UnavailablePmsRefundProvider,
            &AllowGuard,
            &UnavailablePmsRefundMail,
            "req-1",
            20,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_REFUND_PROVIDER_MISSING");
    }

    #[tokio::test]
    async fn settle_leg_unavailable_provider_fails_closed() {
        let repo = Fake {
            payment: Some(payment()),
            property: Some(property()),
            refundable: vec![request_row("approved")],
            ..Fake::default()
        };
        let mut repo = repo;
        let error = settle_booking_change_refunds(
            &mut repo,
            &UnavailablePmsRefundProvider,
            &AllowGuard,
            &UnavailablePmsRefundMail,
            "req-1",
            20,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_REFUND_UNAVAILABLE");
    }
}
