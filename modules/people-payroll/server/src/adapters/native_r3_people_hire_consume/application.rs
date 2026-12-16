//! Ports and orchestration for `consumeHireHandoff`. Owner Pg reads
//! and the one-transaction write unit live in `postgres`; the finance
//! money snapshot and the retained Talent purchase boundary
//! (`hireCommand`: `recruit.offers` authority witness, source-image
//! witness, purchase fences) are composition ports invoked by the
//! Pg unit on its own serializable connection, in retained effect
//! order — the money capture locks the finance sources, prepares
//! and persists inside the owner unit exactly as the retained
//! `money.statement` staged effect, and the boundary checks run
//! before the owner locks and again after the ledger writes. This
//! slice fails closed without either port and never falls back
//! to TS.

use super::domain::{
    ConsumePlan, ConsumeResult, HireActor, HireInput, PayGroupRow, PersonRow, SourceRow, evaluate,
    request_hash, require_consume, today_of,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;
use std::{future::Future, pin::Pin, sync::Arc};

pub type HireFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Opaque Talent-boundary witness threaded from `before` to `after`
/// inside one owner unit (retained: the post-run source image the
/// final guard binds).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HireBoundaryWitness {
    pub image: Option<String>,
    pub history: bool,
}

/// Owner reads on the holding pool (talent source/receipt plans and
/// people-payroll hire group/matches/person plans).
pub trait HireConsumeReads: Send + Sync {
    fn source<'a>(&'a self, id: &'a str, company_id: &'a str) -> HireFuture<'a, Option<SourceRow>>;
    fn receipt_exists<'a>(
        &'a self,
        handoff_id: &'a str,
        company_id: &'a str,
    ) -> HireFuture<'a, bool>;
    fn group<'a>(
        &'a self,
        pay_group_id: &'a str,
        company_id: &'a str,
    ) -> HireFuture<'a, Option<PayGroupRow>>;
    fn matches<'a>(&'a self, company_id: &'a str, email: &'a str)
    -> HireFuture<'a, Vec<PersonRow>>;
    fn person<'a>(
        &'a self,
        person_id: &'a str,
        company_id: &'a str,
    ) -> HireFuture<'a, Option<PersonRow>>;
}

/// Finance money-snapshot port (composition binds the finance Pg
/// implementation; no people-payroll-local substitute exists).
/// Invoked on the owner unit connection in retained effect order
/// (after the compensation insert): the implementation takes the
/// finance source locks, prepares the snapshot for
/// (`talent_hire_compensation`, base, scale 2) and persists it.
pub trait HireMoneyPort: Send + Sync {
    fn capture<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a HireActor,
        plan: &'a ConsumePlan,
    ) -> HireFuture<'a, ()>;
}

/// Retained Talent purchase-boundary port (`hireCommand` in
/// `adapters/people-handoffs.ts`): `before` runs the purchase
/// fences, `people.manage` authority witness, source-image witness
/// and the enforced `recruit.offers` decision on the owner unit
/// connection before the owner locks; `after` re-runs authority
/// and binds the final source image. Enforcement-disabled mode
/// answers both as no-ops in the composition binding. A missing
/// port fails the commit closed (no TS fallback).
pub trait HireBoundaryPort: Send + Sync {
    fn before<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a HireActor,
        input: &'a HireInput,
        key: &'a str,
        now_ms: i64,
    ) -> HireFuture<'a, HireBoundaryWitness>;
    fn after<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a HireActor,
        input: &'a HireInput,
        key: &'a str,
        now_ms: i64,
        witness: &'a HireBoundaryWitness,
    ) -> HireFuture<'a, ()>;
}

/// Replay read + one-transaction staged commit (locks, guards 9-14,
/// person/engagement/compensation inserts, money snapshot insert,
/// talent consumption receipt, workflow ledger). Implemented by
/// `postgres::PgHireConsume` on one pool.
pub trait HireConsumeUnit: Send + Sync {
    fn replay<'a>(
        &'a self,
        key: &'a str,
        request_hash: &str,
    ) -> HireFuture<'a, Option<ConsumeResult>>;
    fn commit<'a>(
        &'a self,
        actor: &'a HireActor,
        input: &'a HireInput,
        key: &'a str,
        plan: &'a ConsumePlan,
        now_ms: i64,
    ) -> HireFuture<'a, ConsumeResult>;
}

pub struct HirePorts {
    pub reads: Arc<dyn HireConsumeReads>,
    pub unit: Arc<dyn HireConsumeUnit>,
}

/// Retained order: gate, replay, source reads + checks, staged
/// commit (boundary, locks, guards, writes, money capture, ledger,
/// boundary re-check). Read faults surface before later domain
/// checks (all facts are read up front; see lane report).
pub async fn consume(
    ports: &HirePorts,
    actor: &HireActor,
    input: &HireInput,
    key: &str,
    now_ms: i64,
) -> Result<ConsumeResult, BusinessError> {
    require_consume(actor)?;
    let record_id = format!("hire-consumption-{key}");
    let hash = request_hash(actor, input, &record_id);
    if let Some(prior) = ports.unit.replay(key, &hash).await? {
        return Ok(prior);
    }
    let source = ports
        .reads
        .source(&input.handoff_id, &actor.company_id)
        .await?;
    let receipt = match &source {
        Some(source) => {
            ports
                .reads
                .receipt_exists(&source.id, &actor.company_id)
                .await?
        }
        None => false,
    };
    let group = ports
        .reads
        .group(&input.pay_group_id, &actor.company_id)
        .await?;
    let matches = match &source {
        Some(source) => {
            ports
                .reads
                .matches(&actor.company_id, &source.email)
                .await?
        }
        None => Vec::new(),
    };
    let person = match &input.reconcile_person_id {
        Some(person_id) => ports.reads.person(person_id, &actor.company_id).await?,
        None => None,
    };
    let plan = evaluate(
        input,
        source,
        receipt,
        group,
        &matches,
        person.as_ref(),
        key,
        &today_of(now_ms),
    )?;
    ports.unit.commit(actor, input, key, &plan, now_ms).await
}

#[cfg(test)]
mod tests {
    use super::super::domain::{PayGroupRow, PersonRow, SourceRow, evaluate, source_digest};
    use super::*;

    #[test]
    fn digest_is_stable_over_projection() {
        // Pinning the DTO serialization the receipt digest binds.
        let source: SourceRow = serde_json::from_value(serde_json::json!({
            "id": "h-1", "offer_id": "o-1", "company_id": "acme-co",
            "branch_id": "br-1", "department_id": null, "candidate_id": "c-1",
            "source_offer_version": 2, "offer_version": 2,
            "offer_status": "accepted", "start_date": "2026-02-01",
            "currency": "THB", "base_amount_minor": 5000000,
            "job_title": "Engineer", "candidate_version": 3,
            "candidate_status": "active", "retention_until": "2026-12-31",
            "legal_name": "Ada", "email": "ada@example.com", "phone": null,
            "privacy_hold": false, "accepted_evidence": "x",
            "consent_evidence": "y"
        }))
        .unwrap();
        let digest = source_digest(&source);
        assert_eq!(digest.len(), 64);
        assert_eq!(digest, source_digest(&source));
        // evaluate remains the single decision point for the ports.
        let plan = evaluate(
            &HireInput {
                handoff_id: "h-1".into(),
                expected_offer_version: 2,
                expected_candidate_version: 3,
                country_code: "TH".into(),
                pay_group_id: "pg-1".into(),
                reconcile_person_id: None,
                expected_person_version: None,
                evidence_ref: "evidence-1".into(),
            },
            Some(source),
            false,
            Some(PayGroupRow {
                id: "pg-1".into(),
                currency: "THB".into(),
                frequency: "monthly".into(),
            }),
            &[] as &[PersonRow],
            None,
            "key-0001",
            "2026-01-15",
        )
        .unwrap();
        assert_eq!(plan.digest, digest);
    }
}
