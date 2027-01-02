use crate::pair_command_transport::{
    CHARGE_TO_ROOM_PACKAGE, PAIR_CHARGE_TARGET_MISMATCH, PAIR_CHARGE_TARGET_REQUIRED,
    PairChargeTargetWire, PairCommandOwner, PairOwnerFuture, PairOwnerRecordedFuture,
    SCOPED_PAIR_COMMAND_SEEN_MAX, charge_payload_hash, domain_target_wire,
    effective_charge_target, sha256_hex,
};
use erpx_identity_access_server::public::field_sharing::{
    CommandEnvelope, FieldSharingKey, PairState, ReceiptOutcome, cross_company_forbidden,
    transport_invalid,
};
use erpx_pms_server::public::guest_account::{
    PgPmsGuestAccountRepository, PmsChargeImportInput, PmsGuestAccountActor,
    PmsGuestAccountCommand, PmsGuestAccountInput, PmsGuestAccountOperation,
    lock_guest_account_sources, pms_guest_account,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId};
use std::{
    collections::{BTreeMap, VecDeque},
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Notify;

const CONFLICTED: &str = "PAIR_COMMAND_CONFLICTED";
const UNAVAILABLE: &str = "PAIR_DESTINATION_UNAVAILABLE";
const NOT_FOUND: &str = "PMS_NOT_FOUND";
const ATTEMPTS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPairChargeTarget {
    pub property_id: String,
    pub account_id: String,
    pub stay_id: String,
    pub description: String,
}

#[derive(Clone)]
pub struct PmsPairTenant {
    pool: DatabasePool,
    actor: PmsGuestAccountActor,
    description: String,
}

impl PmsPairTenant {
    pub fn new(
        pool: DatabasePool,
        actor: PmsGuestAccountActor,
        description: String,
    ) -> Self {
        Self {
            pool,
            actor,
            description,
        }
    }
}

pub struct PmsPairCommandOwner {
    tenants: BTreeMap<CompanyId, PmsPairTenant>,
    seen: Arc<Mutex<Seen>>,
}

impl PmsPairCommandOwner {
    pub fn try_new(
        tenants: BTreeMap<CompanyId, PmsPairTenant>,
    ) -> Result<Self, BusinessError> {
        if tenants.is_empty() {
            return Err(transport_invalid());
        }
        for (company, tenant) in &tenants {
            validate_tenant(company, tenant)?;
        }
        Ok(Self {
            tenants,
            seen: Arc::new(Mutex::new(Seen::new())),
        })
    }

    fn validate(
        &self,
        envelope: &CommandEnvelope,
        target: Option<&PairChargeTargetWire>,
    ) -> Result<(i64, PmsPairTenant, PmsPairChargeTarget), String> {
        let invalid = || transport_invalid().code.to_owned();
        if envelope.validate().is_err()
            || envelope.kind != crate::pair_command_transport::CHARGE_TO_ROOM_KIND
            || envelope.package_id != CHARGE_TO_ROOM_PACKAGE
        {
            return Err(invalid());
        }
        let tenant = self
            .tenants
            .get(&envelope.company_id)
            .ok_or_else(|| cross_company_forbidden().code.to_owned())?;
        if tenant.actor.board.company_id != envelope.company_id.as_str() {
            return Err(cross_company_forbidden().code.to_owned());
        }
        let amount = amount(envelope).ok_or_else(invalid)?;
        let signed = envelope.target.as_ref().map(domain_target_wire);
        check_targets(signed.as_ref(), target)?;
        let effective = effective_charge_target(envelope, target);
        let target = resolved_target(&tenant.description, effective.as_ref())?;
        let recomputed = charge_payload_hash(
            &envelope.pair_id,
            &envelope.package_id,
            &envelope.kind,
            &envelope.purpose,
            &envelope.fields,
            effective.as_ref(),
        )
        .map_err(|_| invalid())?;
        if recomputed != envelope.payload_hash {
            return Err(invalid());
        }
        Ok((amount, tenant.clone(), target))
    }

    async fn pair_gate_persisted(
        &self,
        tenant: &PmsPairTenant,
        envelope: &CommandEnvelope,
    ) -> Result<(), String> {
        let pair_row = sqlx::query_as::<_, (String, Option<i64>, i64, String)>(
            "SELECT state, expires_at, floor(extract(epoch from clock_timestamp())*1000)::bigint, grant_revision FROM installation_pairs WHERE id=$1 AND company_id=$2",
        )
        .bind(envelope.pair_id.as_str())
        .bind(envelope.company_id.as_str())
        .fetch_optional(tenant.pool.raw())
        .await;
        match pair_row {
            Ok(Some((state, expires_at, db_now, grant_revision))) => pair_gate(
                Some(&state),
                expires_at,
                db_now,
                &grant_revision,
                &envelope.grant_revision,
            ),
            Ok(None) => Err("INSTALLATION_PAIR_NOT_FOUND".to_owned()),
            Err(_) => Err(UNAVAILABLE.to_owned()),
        }
    }

    async fn durable_outcome(
        &self,
        tenant: &PmsPairTenant,
        envelope: &CommandEnvelope,
        target: &PmsPairChargeTarget,
        amount: i64,
    ) -> Durable {
        let remote_key = source_key(envelope);
        let own = sqlx::query_as::<_, (String, String, String, String)>(
            "SELECT s.property_id, p.company_id, p.branch_id, r.data_json FROM pms_sources s \
             JOIN pms_records r ON r.id=s.record_id AND r.property_id=s.property_id AND r.kind='entry' \
             JOIN pms_properties p ON p.id=s.property_id \
             WHERE s.property_id=$1 AND s.source_key=$2",
        )
        .bind(&target.property_id)
        .bind(&remote_key)
        .fetch_optional(tenant.pool.raw())
        .await;
        match own {
            Ok(Some((property_id, company_id, branch_id, data_json))) => {
                return Durable::Found(durable_source_outcome(
                    &property_id,
                    &company_id,
                    &branch_id,
                    envelope.company_id.as_str(),
                    tenant.actor.board.branch_id.as_deref(),
                    &data_json,
                    target,
                    amount,
                    &remote_key,
                ));
            }
            Ok(None) => {}
            Err(_) => return Durable::Retry,
        }
        let others = sqlx::query_as::<_, (String, String, String, String)>(
            "SELECT s.property_id, p.company_id, p.branch_id, r.data_json FROM pms_sources s \
             JOIN pms_records r ON r.id=s.record_id AND r.property_id=s.property_id AND r.kind='entry' \
             JOIN pms_properties p ON p.id=s.property_id \
             WHERE s.source_key=$1 \
             ORDER BY s.property_id, p.company_id",
        )
        .bind(&remote_key)
        .fetch_all(tenant.pool.raw())
        .await;
        match others {
            Ok(rows) => match fallback_outcome(
                &rows,
                envelope.company_id.as_str(),
                tenant.actor.board.branch_id.as_deref(),
                target,
                amount,
                &remote_key,
            ) {
                Some(outcome) => Durable::Found(outcome),
                None => Durable::Miss,
            },
            Err(_) => Durable::Retry,
        }
    }

    async fn durable_exact(
        &self,
        tenant: &PmsPairTenant,
        envelope: &CommandEnvelope,
        target: &PmsPairChargeTarget,
        amount: i64,
    ) -> Result<Option<(ReceiptOutcome, Option<String>)>, ()> {
        for probe in 0..ATTEMPTS {
            match self.durable_outcome(tenant, envelope, target, amount).await {
                Durable::Found(outcome) => return Ok(Some(outcome)),
                Durable::Miss => return Ok(None),
                Durable::Retry if probe + 1 < ATTEMPTS => {
                    tokio::time::sleep(Duration::from_millis(10 * (1 << probe))).await;
                }
                Durable::Retry => return Err(()),
            }
        }
        Err(())
    }

    async fn run(
        &self,
        tenant: &PmsPairTenant,
        envelope: &CommandEnvelope,
        amount: i64,
        target: &PmsPairChargeTarget,
    ) -> (ReceiptOutcome, Option<String>) {
        let denied = |code: &str| (ReceiptOutcome::Denied, Some(code.to_owned()));
        let durable = match self.durable_exact(tenant, envelope, target, amount).await {
            Ok(durable) => durable,
            Err(()) => return denied(UNAVAILABLE),
        };
        let gate = if durable.is_some() {
            Ok(())
        } else {
            self.pair_gate_persisted(tenant, envelope).await
        };
        match preflight(durable, gate) {
            Ok(Some(outcome)) => return outcome,
            Ok(None) => {}
            Err(code) => return denied(&code),
        }
        let key = match CommandKey::new(format!(
            "pair-charge:{}",
            sha256_hex(source_key(envelope).as_bytes())
        )) {
            Ok(key) => key,
            Err(_) => return denied(transport_invalid().code),
        };
        for attempt in 0..ATTEMPTS {
            match self.attempt(tenant, envelope, amount, target, &key).await {
                Attempt::Done(outcome) => return outcome,
                Attempt::Retry if attempt + 1 < ATTEMPTS => {
                    tokio::time::sleep(Duration::from_millis(10 * (1 << attempt))).await;
                }
                Attempt::Retry => return denied(UNAVAILABLE),
            }
        }
        denied(UNAVAILABLE)
    }

    async fn attempt(
        &self,
        tenant: &PmsPairTenant,
        envelope: &CommandEnvelope,
        amount: i64,
        target: &PmsPairChargeTarget,
        key: &CommandKey,
    ) -> Attempt {
        use Attempt::{Done, Retry};
        let denied = |code: &str| Done((ReceiptOutcome::Denied, Some(code.to_owned())));
        let mut tx = match tenant.pool.raw().begin().await {
            Ok(tx) => tx,
            Err(error) if retryable_sql(&error) => return Retry,
            Err(_) => return denied(UNAVAILABLE),
        };
        if let Err(error) = sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
        {
            drop(tx);
            return if retryable_sql(&error) {
                Retry
            } else {
                denied(UNAVAILABLE)
            };
        }
        if let Err(error) = lock_guest_account_sources(&mut *tx).await {
            drop(tx);
            return if retryable_tx(&error) {
                Retry
            } else {
                denied(UNAVAILABLE)
            };
        }
        let version = sqlx::query_scalar::<_, i64>(
            "SELECT version FROM pms_properties WHERE id=$1 AND company_id=$2 \
             AND ($3::text IS NULL OR branch_id=$3)",
        )
        .bind(&target.property_id)
        .bind(envelope.company_id.as_str())
        .bind(tenant.actor.board.branch_id.as_deref())
        .fetch_optional(&mut *tx)
        .await;
        let expected = match version {
            Ok(Some(version)) => version,
            Ok(None) => {
                drop(tx);
                return denied(NOT_FOUND);
            }
            Err(error) => {
                drop(tx);
                return if retryable_sql(&error) {
                    Retry
                } else {
                    denied(UNAVAILABLE)
                };
            }
        };
        let remote_key = source_key(envelope);
        let existing = sqlx::query_scalar::<_, String>(
            "SELECT r.data_json FROM pms_sources s \
             JOIN pms_records r ON r.id=s.record_id AND r.property_id=s.property_id AND r.kind='entry' \
             WHERE s.property_id=$1 AND s.source_key=$2",
        )
        .bind(&target.property_id)
        .bind(&remote_key)
        .fetch_optional(&mut *tx)
        .await;
        let existing = match existing {
            Ok(existing) => existing,
            Err(error) => {
                drop(tx);
                return if retryable_sql(&error) {
                    Retry
                } else {
                    denied(UNAVAILABLE)
                };
            }
        };
        if let Some(outcome) = committed_outcome(existing.as_deref(), target, amount, &remote_key) {
            drop(tx);
            return Done(outcome);
        }
        let command = PmsGuestAccountCommand {
            operation: PmsGuestAccountOperation::ChargeImport,
            property_id: target.property_id.clone(),
            expected_version: expected,
            input: PmsGuestAccountInput::ChargeImport(PmsChargeImportInput {
                account_id: target.account_id.clone(),
                stay_id: target.stay_id.clone(),
                source_key: remote_key.clone(),
                description: target.description.clone(),
                net: amount,
                service: 0,
                tax: 0,
                total: amount,
            }),
        };
        let pair_row = sqlx::query_as::<_, (String, Option<i64>, i64, String)>(
            "SELECT state, expires_at, floor(extract(epoch from clock_timestamp())*1000)::bigint, grant_revision FROM installation_pairs WHERE id=$1 AND company_id=$2 FOR SHARE",
        )
        .bind(envelope.pair_id.as_str())
        .bind(envelope.company_id.as_str())
        .fetch_optional(&mut *tx)
        .await;
        match pair_row {
            Ok(Some((state, expires_at, db_now, grant_revision))) => {
                if let Err(code) = pair_gate(
                    Some(&state),
                    expires_at,
                    db_now,
                    &grant_revision,
                    &envelope.grant_revision,
                ) {
                    drop(tx);
                    return denied(&code);
                }
            }
            Ok(None) => {
                drop(tx);
                return denied("INSTALLATION_PAIR_NOT_FOUND");
            }
            Err(error) => {
                drop(tx);
                return if retryable_sql(&error) {
                    Retry
                } else {
                    denied(UNAVAILABLE)
                };
            }
        }
        let stay = sqlx::query_scalar::<_, String>(
            "SELECT r.data_json FROM pms_records r \
             JOIN pms_properties p ON p.id=r.property_id AND p.company_id=$3 \
             AND ($4::text IS NULL OR p.branch_id=$4) \
             WHERE r.property_id=$1 AND r.id=$2 AND r.kind='stay'",
        )
        .bind(&target.property_id)
        .bind(&target.stay_id)
        .bind(envelope.company_id.as_str())
        .bind(tenant.actor.board.branch_id.as_deref())
        .fetch_optional(&mut *tx)
        .await;
        let stay_json = match stay {
            Ok(stay_json) => stay_json,
            Err(error) => {
                drop(tx);
                return if retryable_sql(&error) {
                    Retry
                } else {
                    denied(UNAVAILABLE)
                };
            }
        };
        if let Err(outcome) = stay_gate(stay_json.as_deref(), &target.account_id) {
            drop(tx);
            return Done(outcome);
        }
        let mut repository = PgPmsGuestAccountRepository::new(&mut tx);
        let result = pms_guest_account(
            &tenant.actor,
            key,
            &command,
            &mut repository,
            now_millis(),
        )
        .await;
        drop(repository);
        match result {
            Ok(_) => {
                let committed = sqlx::query_scalar::<_, String>(
                    "SELECT r.data_json FROM pms_sources s \
                     JOIN pms_records r ON r.id=s.record_id AND r.property_id=s.property_id AND r.kind='entry' \
                     WHERE s.property_id=$1 AND s.source_key=$2",
                )
                .bind(&target.property_id)
                .bind(&remote_key)
                .fetch_optional(&mut *tx)
                .await;
                match committed {
                    Ok(Some(data_json)) => match source_matches(
                        &data_json,
                        target,
                        amount,
                        &remote_key,
                    ) {
                        Ok(true) => {}
                        Ok(false) => {
                            drop(tx);
                            return Done((
                                ReceiptOutcome::Conflicted,
                                Some(CONFLICTED.to_owned()),
                            ));
                        }
                        Err(()) => {
                            drop(tx);
                            return denied(UNAVAILABLE);
                        }
                    },
                    Ok(None) => {
                        drop(tx);
                        return denied(UNAVAILABLE);
                    }
                    Err(error) => {
                        drop(tx);
                        return if retryable_sql(&error) {
                            Retry
                        } else {
                            denied(UNAVAILABLE)
                        };
                    }
                }
                match tx.commit().await {
                    Ok(()) => Done((ReceiptOutcome::Confirmed, None)),
                    Err(error) => {
                        match self.durable_outcome(tenant, envelope, target, amount).await {
                            Durable::Found(outcome) => Done(outcome),
                            Durable::Retry => Retry,
                            Durable::Miss if retryable_sql(&error) => Retry,
                            Durable::Miss => denied(UNAVAILABLE),
                        }
                    }
                }
            }
            Err(error) => {
                drop(tx);
                match self.durable_outcome(tenant, envelope, target, amount).await {
                    Durable::Found(outcome) => return Done(outcome),
                    Durable::Retry => return Retry,
                    Durable::Miss => {}
                }
                if retryable_tx(&error) {
                    return Retry;
                }
                match error {
                    PgTransactionError::Business(error) => denied(error.code),
                    PgTransactionError::Persistence(_) => denied(UNAVAILABLE),
                }
            }
        }
    }
}

impl PairCommandOwner for PmsPairCommandOwner {
    fn execute<'a>(&'a self, envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
        self.execute_addressed(envelope, None)
    }

    fn execute_addressed<'a>(
        &'a self,
        envelope: &'a CommandEnvelope,
        target: Option<&'a PairChargeTargetWire>,
    ) -> PairOwnerFuture<'a> {
        Box::pin(async move {
            let (amount, tenant, resolved) = match self.validate(envelope, target) {
                Ok(resolved) => resolved,
                Err(code) => return (ReceiptOutcome::Denied, Some(code)),
            };
            let identity = charge_identity(
                envelope.company_id.as_str(),
                tenant.actor.board.branch_id.as_deref(),
                &envelope.payload_hash,
                amount,
                &resolved,
            );
            flight(
                &self.seen,
                &envelope.command_id,
                identity,
                self.run(&tenant, envelope, amount, &resolved),
            )
            .await
        })
    }

    fn recorded<'a>(
        &'a self,
        envelope: &'a CommandEnvelope,
        target: Option<&'a PairChargeTargetWire>,
    ) -> PairOwnerRecordedFuture<'a> {
        Box::pin(async move {
            let (amount, tenant, resolved) = match self.validate(envelope, target) {
                Ok(resolved) => resolved,
                Err(_) => return None,
            };
            let identity = charge_identity(
                envelope.company_id.as_str(),
                tenant.actor.board.branch_id.as_deref(),
                &envelope.payload_hash,
                amount,
                &resolved,
            );
            loop {
                let step = {
                    let mut guard = lock(&self.seen);
                    if let Some((known, outcome, reason)) =
                        guard.completed.get(&envelope.command_id)
                    {
                        Step::Done(if *known == identity {
                            (*outcome, reason.clone())
                        } else {
                            (
                                ReceiptOutcome::Conflicted,
                                Some(CONFLICTED.to_owned()),
                            )
                        })
                    } else if let Some(flight) = guard.in_flight.get_mut(&envelope.command_id)
                    {
                        if flight.identity != identity {
                            Step::Done((
                                ReceiptOutcome::Conflicted,
                                Some(CONFLICTED.to_owned()),
                            ))
                        } else {
                            let notify = Arc::new(Notify::new());
                            flight.waiters.push(notify.clone());
                            let mut notified = Box::pin(notify.clone().notified_owned());
                            notified.as_mut().enable();
                            Step::Wait(
                                Waiter {
                                    seen: self.seen.clone(),
                                    id: envelope.command_id.to_owned(),
                                    notify,
                                },
                                notified,
                            )
                        }
                    } else {
                        break;
                    }
                };
                match step {
                    Step::Done(outcome) => return Some(outcome),
                    Step::Wait(waiter, notified) => {
                        notified.await;
                        drop(waiter);
                    }
                    Step::Lead(_) => break,
                }
            }
            match self
                .durable_exact(&tenant, envelope, &resolved, amount)
                .await
            {
                Ok(Some(outcome)) => Some(outcome),
                Ok(None) | Err(()) => None,
            }
        })
    }
}

enum Durable {
    Found((ReceiptOutcome, Option<String>)),
    Miss,
    Retry,
}

enum Attempt {
    Done((ReceiptOutcome, Option<String>)),
    Retry,
}

struct Seen {
    completed: BTreeMap<String, (String, ReceiptOutcome, Option<String>)>,
    order: VecDeque<String>,
    in_flight: BTreeMap<String, InFlight>,
}

struct InFlight {
    identity: String,
    waiters: Vec<Arc<Notify>>,
}

impl Seen {
    fn new() -> Self {
        Self {
            completed: BTreeMap::new(),
            order: VecDeque::new(),
            in_flight: BTreeMap::new(),
        }
    }
}

struct Leader {
    seen: Arc<Mutex<Seen>>,
    id: String,
    identity: String,
    active: bool,
}

impl Drop for Leader {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let waiters = {
            let mut seen = lock(&self.seen);
            match seen.in_flight.remove(&self.id) {
                Some(flight) if flight.identity == self.identity => flight.waiters,
                Some(flight) => {
                    seen.in_flight.insert(self.id.clone(), flight);
                    Vec::new()
                }
                None => Vec::new(),
            }
        };
        for waiter in &waiters {
            waiter.notify_one();
        }
    }
}

struct Waiter {
    seen: Arc<Mutex<Seen>>,
    id: String,
    notify: Arc<Notify>,
}

impl Drop for Waiter {
    fn drop(&mut self) {
        let mut seen = lock(&self.seen);
        if let Some(flight) = seen.in_flight.get_mut(&self.id) {
            flight
                .waiters
                .retain(|waiter| !Arc::ptr_eq(waiter, &self.notify));
        }
    }
}

enum Step {
    Done((ReceiptOutcome, Option<String>)),
    Wait(Waiter, Pin<Box<tokio::sync::futures::OwnedNotified>>),
    Lead(Leader),
}

fn lock(seen: &Arc<Mutex<Seen>>) -> std::sync::MutexGuard<'_, Seen> {
    seen.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

async fn flight<Fut>(
    seen: &Arc<Mutex<Seen>>,
    id: &str,
    identity: String,
    run: Fut,
) -> (ReceiptOutcome, Option<String>)
where
    Fut: Future<Output = (ReceiptOutcome, Option<String>)>,
{
    let conflicted = || (ReceiptOutcome::Conflicted, Some(CONFLICTED.to_owned()));
    loop {
        let step = {
            let mut guard = lock(seen);
            if let Some((known, outcome, reason)) = guard.completed.get(id) {
                Step::Done(if *known == identity {
                    (*outcome, reason.clone())
                } else {
                    conflicted()
                })
            } else if let Some(flight) = guard.in_flight.get_mut(id) {
                if flight.identity != identity {
                    Step::Done(conflicted())
                } else {
                    let notify = Arc::new(Notify::new());
                    flight.waiters.push(notify.clone());
                    let mut notified = Box::pin(notify.clone().notified_owned());
                    notified.as_mut().enable();
                    Step::Wait(
                        Waiter {
                            seen: seen.clone(),
                            id: id.to_owned(),
                            notify,
                        },
                        notified,
                    )
                }
            } else {
                guard.in_flight.insert(
                    id.to_owned(),
                    InFlight {
                        identity: identity.clone(),
                        waiters: Vec::new(),
                    },
                );
                Step::Lead(Leader {
                    seen: seen.clone(),
                    id: id.to_owned(),
                    identity: identity.clone(),
                    active: true,
                })
            }
        };
        match step {
            Step::Done(outcome) => return outcome,
            Step::Wait(waiter, notified) => {
                notified.await;
                drop(waiter);
            }
            Step::Lead(mut leader) => {
                let outcome = run.await;
                let waiters = {
                    let mut guard = lock(seen);
                    leader.active = false;
                    let flight = guard.in_flight.remove(id);
                    if stable(outcome.0)
                        && guard
                            .completed
                            .insert(id.to_owned(), (identity, outcome.0, outcome.1.clone()))
                            .is_none()
                    {
                        guard.order.push_back(id.to_owned());
                    }
                    while guard.completed.len() > SCOPED_PAIR_COMMAND_SEEN_MAX {
                        let Some(oldest) = guard.order.pop_front() else {
                            break;
                        };
                        if oldest != id {
                            guard.completed.remove(&oldest);
                        }
                    }
                    flight.map(|flight| flight.waiters).unwrap_or_default()
                };
                for waiter in &waiters {
                    waiter.notify_one();
                }
                return outcome;
            }
        }
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
}

fn validate_tenant(company: &CompanyId, tenant: &PmsPairTenant) -> Result<(), BusinessError> {
    let invalid = || transport_invalid();
    let board = &tenant.actor.board;
    if board.company_id != company.as_str()
        || !valid_id(&board.user_id)
        || board.department_id.is_some()
        || board.branch_id.as_deref().is_some_and(|branch| !valid_id(branch))
        || !board.has("pms.read")
        || !board.has("pms.charge.import_pos")
        || !board.modules.iter().any(|module| module == "pms")
        || board.expires_at <= 0
        || !valid_id(&tenant.actor.assignment_id)
        || !valid_id(&tenant.actor.role)
        || tenant.actor.revision < 0
        || tenant.actor.assignment_version < 1
        || ecma_trim(&tenant.description).is_empty()
        || tenant.description.chars().count() > 200
        || tenant.description.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    Ok(())
}

fn resolved_target(
    description: &str,
    target: Option<&PairChargeTargetWire>,
) -> Result<PmsPairChargeTarget, String> {
    let Some(target) = target else {
        return Err(PAIR_CHARGE_TARGET_REQUIRED.to_owned());
    };
    target.validate().map_err(|error| error.code.to_owned())?;
    Ok(PmsPairChargeTarget {
        property_id: target.property_id.clone(),
        account_id: target.account_id.clone(),
        stay_id: target.stay_id.clone(),
        description: description.to_owned(),
    })
}

fn check_targets(
    signed: Option<&PairChargeTargetWire>,
    explicit: Option<&PairChargeTargetWire>,
) -> Result<(), String> {
    if let (Some(signed), Some(explicit)) = (signed, explicit) {
        if signed != explicit {
            return Err(transport_invalid().code.to_owned());
        }
    }
    if let Some(signed) = signed {
        signed.validate().map_err(|error| error.code.to_owned())?;
    }
    if let Some(explicit) = explicit {
        explicit.validate().map_err(|error| error.code.to_owned())?;
    }
    Ok(())
}

fn charge_identity(
    company_id: &str,
    branch_id: Option<&str>,
    payload_hash: &str,
    amount: i64,
    target: &PmsPairChargeTarget,
) -> String {
    serde_json::to_string(&(
        company_id,
        branch_id,
        payload_hash,
        amount,
        &target.property_id,
        &target.account_id,
        &target.stay_id,
    ))
    .unwrap_or_else(|_| payload_hash.to_owned())
}

fn preflight(
    durable: Option<(ReceiptOutcome, Option<String>)>,
    gate: Result<(), String>,
) -> Result<Option<(ReceiptOutcome, Option<String>)>, String> {
    if let Some(outcome) = durable {
        return Ok(Some(outcome));
    }
    gate?;
    Ok(None)
}

fn pair_gate(
    state: Option<&str>,
    expires_at: Option<i64>,
    db_now: i64,
    grant_revision: &str,
    expected_grant_revision: &str,
) -> Result<(), String> {
    if grant_revision != expected_grant_revision {
        return Err("FIELD_SHARING_POLICY_STALE".to_owned());
    }
    pair_acceptance(state, expires_at, db_now)
}

fn pair_acceptance(state: Option<&str>, expires_at: Option<i64>, now: i64) -> Result<(), String> {
    let expired = expires_at.is_some_and(|expiry| now >= expiry);
    match state.and_then(PairState::parse) {
        Some(PairState::Active) => {
            if expired {
                Err("INSTALLATION_PAIR_EXPIRED".to_owned())
            } else {
                Ok(())
            }
        }
        Some(PairState::Revoked) => Err("INSTALLATION_PAIR_REVOKED".to_owned()),
        Some(PairState::Detached) => Err("INSTALLATION_PAIR_DETACHED".to_owned()),
        Some(PairState::Suspended) => Err("INSTALLATION_PAIR_SUSPENDED".to_owned()),
        Some(PairState::Proposed) => Err(if expired {
            "INSTALLATION_PAIR_EXPIRED".to_owned()
        } else {
            "INSTALLATION_PAIR_NOT_ACTIVE".to_owned()
        }),
        None => Err(match state {
            None => "INSTALLATION_PAIR_NOT_FOUND".to_owned(),
            Some("expired") => "INSTALLATION_PAIR_EXPIRED".to_owned(),
            Some(_) => "INSTALLATION_PAIR_NOT_ACTIVE".to_owned(),
        }),
    }
}

fn retryable_sql(error: &sqlx::Error) -> bool {
    retryable_state(error.as_database_error().and_then(|e| e.code()).as_deref())
}

fn retryable_state(state: Option<&str>) -> bool {
    matches!(state, Some("40001" | "40P01"))
}

fn retryable_tx(error: &PgTransactionError<BusinessError>) -> bool {
    matches!(error, PgTransactionError::Persistence(persistence) if persistence.retryable())
}

fn stable(outcome: ReceiptOutcome) -> bool {
    matches!(
        outcome,
        ReceiptOutcome::Confirmed | ReceiptOutcome::Conflicted
    )
}

fn fallback_outcome(
    rows: &[(String, String, String, String)],
    company: &str,
    branch: Option<&str>,
    target: &PmsPairChargeTarget,
    amount: i64,
    source_key: &str,
) -> Option<(ReceiptOutcome, Option<String>)> {
    if rows
        .iter()
        .any(|(_, row_company, _, _)| row_company.as_str() != company)
    {
        return Some((
            ReceiptOutcome::Denied,
            Some(cross_company_forbidden().code.to_owned()),
        ));
    }
    if rows
        .iter()
        .any(|(_, _, row_branch, _)| branch.is_some_and(|scoped| scoped != row_branch.as_str()))
    {
        return Some((ReceiptOutcome::Denied, Some(NOT_FOUND.to_owned())));
    }
    rows.first()
        .map(|(property_id, company_id, branch_id, data_json)| {
            durable_source_outcome(
                property_id,
                company_id,
                branch_id,
                company,
                branch,
                data_json,
                target,
                amount,
                source_key,
            )
        })
}

fn durable_source_outcome(
    property_id: &str,
    company_id: &str,
    branch_id: &str,
    company: &str,
    branch: Option<&str>,
    data_json: &str,
    target: &PmsPairChargeTarget,
    amount: i64,
    source_key: &str,
) -> (ReceiptOutcome, Option<String>) {
    if company_id != company {
        return (
            ReceiptOutcome::Denied,
            Some(cross_company_forbidden().code.to_owned()),
        );
    }
    if branch.is_some_and(|scoped| scoped != branch_id) {
        return (ReceiptOutcome::Denied, Some(NOT_FOUND.to_owned()));
    }
    if property_id != target.property_id {
        return (ReceiptOutcome::Conflicted, Some(CONFLICTED.to_owned()));
    }
    source_outcome(data_json, target, amount, source_key)
}

fn source_outcome(
    data_json: &str,
    target: &PmsPairChargeTarget,
    amount: i64,
    source_key: &str,
) -> (ReceiptOutcome, Option<String>) {
    match source_matches(data_json, target, amount, source_key) {
        Ok(true) => (ReceiptOutcome::Confirmed, None),
        Ok(false) => (ReceiptOutcome::Conflicted, Some(CONFLICTED.to_owned())),
        Err(()) => (ReceiptOutcome::Denied, Some(UNAVAILABLE.to_owned())),
    }
}

fn committed_outcome(
    data_json: Option<&str>,
    target: &PmsPairChargeTarget,
    amount: i64,
    source_key: &str,
) -> Option<(ReceiptOutcome, Option<String>)> {
    data_json.map(|data_json| source_outcome(data_json, target, amount, source_key))
}

fn ecma_trim(value: &str) -> &str {
    value.trim_matches(|c: char| {
        matches!(
            c,
            '\u{0009}'
                | '\u{000A}'
                | '\u{000B}'
                | '\u{000C}'
                | '\u{000D}'
                | '\u{0020}'
                | '\u{00A0}'
                | '\u{1680}'
                | '\u{2000}'
                ..='\u{200A}'
                    | '\u{2028}'
                    | '\u{2029}'
                    | '\u{202F}'
                    | '\u{205F}'
                    | '\u{3000}'
                    | '\u{FEFF}'
        )
    })
}

fn source_matches(
    data_json: &str,
    target: &PmsPairChargeTarget,
    amount: i64,
    source_key: &str,
) -> Result<bool, ()> {
    let value: serde_json::Value = serde_json::from_str(data_json).map_err(|_| ())?;
    let text = |key: &str| value.get(key).and_then(|item| item.as_str());
    Ok(text("guestAccountId") == Some(target.account_id.as_str())
        && text("stayId") == Some(target.stay_id.as_str())
        && text("kind") == Some("charge")
        && text("description") == Some(ecma_trim(&target.description))
        && text("sourceKey") == Some(source_key)
        && text("originalId") == Some("")
        && text("method") == Some("")
        && entry_currency_ok(&value)
        && value.get("total").and_then(|item| item.as_i64()) == Some(amount)
        && value.get("net").and_then(|item| item.as_i64()) == Some(amount)
        && value.get("service").and_then(|item| item.as_i64()) == Some(0)
        && value.get("tax").and_then(|item| item.as_i64()) == Some(0))
}

fn entry_currency_ok(value: &serde_json::Value) -> bool {
    match value.get("currency") {
        None => true,
        Some(serde_json::Value::String(currency)) => currency.is_empty() || currency == "THB",
        Some(_) => false,
    }
}

fn stay_matches(data_json: &str, account_id: &str) -> Result<bool, ()> {
    let value: serde_json::Value = serde_json::from_str(data_json).map_err(|_| ())?;
    let state = value.get("state").and_then(|item| item.as_str());
    Ok(
        value.get("guestAccountId").and_then(|item| item.as_str()) == Some(account_id)
            && matches!(state, Some("reserved") | Some("in_house")),
    )
}

fn stay_gate(
    data_json: Option<&str>,
    account_id: &str,
) -> Result<(), (ReceiptOutcome, Option<String>)> {
    match data_json {
        None => Err((ReceiptOutcome::Denied, Some(NOT_FOUND.to_owned()))),
        Some(data_json) => match stay_matches(data_json, account_id) {
            Ok(true) => Ok(()),
            Ok(false) => Err((
                ReceiptOutcome::Denied,
                Some(PAIR_CHARGE_TARGET_MISMATCH.to_owned()),
            )),
            Err(()) => Err((ReceiptOutcome::Denied, Some(UNAVAILABLE.to_owned()))),
        },
    }
}

fn key() -> FieldSharingKey {
    let publications = crate::pair_command_transport::charge_to_room_field_publications();
    publications[0].key.clone()
}

fn source_key(envelope: &CommandEnvelope) -> String {
    ecma_trim(&envelope.command_id).to_owned()
}

fn amount(envelope: &CommandEnvelope) -> Option<i64> {
    let [field] = envelope.fields.as_slice() else {
        return None;
    };
    if field.key != key() || field.masked || field.value <= 0 {
        return None;
    }
    Some(field.value)
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };

    fn bound() -> PmsPairChargeTarget {
        PmsPairChargeTarget {
            property_id: "property-1".to_owned(),
            account_id: "account-1".to_owned(),
            stay_id: "stay-1".to_owned(),
            description: "POS room charge".to_owned(),
        }
    }

    fn addressed(property_id: &str, account_id: &str, stay_id: &str) -> PairChargeTargetWire {
        PairChargeTargetWire {
            property_id: property_id.to_owned(),
            account_id: account_id.to_owned(),
            stay_id: stay_id.to_owned(),
        }
    }

    #[test]
    fn legacy_charge_without_target_is_denied() {
        assert_eq!(
            resolved_target("POS room charge", None).unwrap_err(),
            PAIR_CHARGE_TARGET_REQUIRED
        );
        assert_eq!(
            charge_identity(
                "company-1",
                Some("branch-1"),
                "a".repeat(64).as_str(),
                1500,
                &bound()
            ),
            charge_identity(
                "company-1",
                Some("branch-1"),
                "a".repeat(64).as_str(),
                1500,
                &bound()
            )
        );
        assert_ne!(
            charge_identity(
                "company-1",
                Some("branch-1"),
                "a".repeat(64).as_str(),
                1500,
                &bound()
            ),
            charge_identity(
                "company-1",
                Some("branch-1"),
                "a".repeat(64).as_str(),
                1600,
                &bound()
            )
        );
        assert_ne!(
            charge_identity(
                "company-1",
                Some("branch-1"),
                "a".repeat(64).as_str(),
                1500,
                &bound()
            ),
            charge_identity(
                "company-2",
                Some("branch-1"),
                "a".repeat(64).as_str(),
                1500,
                &bound()
            )
        );
        assert_ne!(
            charge_identity(
                "company-1",
                Some("branch-1"),
                "a".repeat(64).as_str(),
                1500,
                &bound()
            ),
            charge_identity(
                "company-1",
                Some("branch-2"),
                "a".repeat(64).as_str(),
                1500,
                &bound()
            )
        );
        assert_ne!(
            charge_identity(
                "company-1",
                Some("branch-1"),
                "a".repeat(64).as_str(),
                1500,
                &bound()
            ),
            charge_identity(
                "company-1",
                None,
                "a".repeat(64).as_str(),
                1500,
                &bound()
            )
        );
    }

    #[test]
    fn addressed_charge_resolves_within_tenant_property() {
        let resolved = resolved_target(
            "POS room charge",
            Some(&addressed("property-1", "account-2", "stay-2")),
        )
        .unwrap();
        assert_eq!(resolved.property_id, "property-1");
        assert_eq!(resolved.account_id, "account-2");
        assert_eq!(resolved.stay_id, "stay-2");
        assert_eq!(resolved.description, "POS room charge");
        assert_ne!(
            charge_identity("company-1", Some("branch-1"), "h", 1500, &resolved),
            charge_identity("company-1", Some("branch-1"), "h", 1500, &bound())
        );
        assert_eq!(
            resolved_target(
                "POS room charge",
                Some(&addressed("property-1", "account-1", "stay-1"))
            )
            .unwrap(),
            bound()
        );
        let other = resolved_target(
            "POS room charge",
            Some(&addressed("property-9", "account-1", "stay-1")),
        )
        .unwrap();
        assert_eq!(other.property_id, "property-9");
    }

    #[test]
    fn addressed_charge_property_text_still_validated() {
        assert_eq!(
            resolved_target(
                "POS room charge",
                Some(&addressed("property 1", "account-1", "stay-1"))
            )
            .unwrap_err(),
            transport_invalid().code
        );
    }

    #[test]
    fn stay_must_link_to_account_in_active_state() {
        let data_json = r#"{"guestAccountId":"account-2","state":"in_house"}"#;
        assert_eq!(stay_matches(data_json, "account-2").unwrap(), true);
        assert_eq!(
            stay_matches(
                r#"{"guestAccountId":"account-2","state":"reserved"}"#,
                "account-2"
            )
            .unwrap(),
            true
        );
        assert_eq!(stay_matches(data_json, "account-1").unwrap(), false);
        assert_eq!(
            stay_matches(
                r#"{"guestAccountId":"account-2","state":"checked_out"}"#,
                "account-2"
            )
            .unwrap(),
            false
        );
        assert_eq!(stay_matches("not json", "account-2"), Err(()));
        assert_eq!(
            stay_matches(r#"{"guestAccountId":"account-2"}"#, "account-2").unwrap(),
            false
        );
    }

    #[test]
    fn foreign_or_inactive_room_fails_closed_on_apply() {
        assert_eq!(
            stay_gate(None, "account-2"),
            Err((ReceiptOutcome::Denied, Some(NOT_FOUND.to_owned())))
        );
        assert_eq!(
            stay_gate(
                Some(r#"{"guestAccountId":"account-2","state":"checked_out"}"#),
                "account-2"
            ),
            Err((
                ReceiptOutcome::Denied,
                Some(PAIR_CHARGE_TARGET_MISMATCH.to_owned())
            ))
        );
        assert_eq!(
            stay_gate(
                Some(r#"{"guestAccountId":"account-1","state":"in_house"}"#),
                "account-2"
            ),
            Err((
                ReceiptOutcome::Denied,
                Some(PAIR_CHARGE_TARGET_MISMATCH.to_owned())
            ))
        );
        assert_eq!(
            stay_gate(Some("not json"), "account-2"),
            Err((ReceiptOutcome::Denied, Some(UNAVAILABLE.to_owned())))
        );
        assert_eq!(
            stay_gate(
                Some(r#"{"guestAccountId":"account-2","state":"in_house"}"#),
                "account-2"
            ),
            Ok(())
        );
        assert_eq!(
            stay_gate(
                Some(r#"{"guestAccountId":"account-2","state":"reserved"}"#),
                "account-2"
            ),
            Ok(())
        );
    }

    #[test]
    fn durable_source_entry_must_match_resolved_target() {
        let data_json = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        assert_eq!(
            source_matches(data_json, &same, 1500, "cmd-1").unwrap(),
            true
        );
        assert_eq!(
            source_matches(data_json, &same, 1600, "cmd-1").unwrap(),
            false
        );
        assert_eq!(
            source_matches(data_json, &bound(), 1500, "cmd-1").unwrap(),
            false
        );
        assert_eq!(source_matches("not json", &same, 1500, "cmd-1"), Err(()));
        assert_eq!(
            source_matches(r#"{"guestAccountId":"account-2"}"#, &same, 1500, "cmd-1").unwrap(),
            false
        );
    }

    #[test]
    fn replay_confirms_only_exact_original_charge_posting_not_compensation() {
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        let compensation = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"adjustment","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":"entry-1"}"#;
        assert_eq!(
            source_matches(compensation, &same, 1500, "cmd-1").unwrap(),
            false
        );
        assert_eq!(
            source_outcome(compensation, &same, 1500, "cmd-1"),
            (
                ReceiptOutcome::Conflicted,
                Some(CONFLICTED.to_owned())
            )
        );
        let other_description = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"Minibar","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        assert_eq!(
            source_matches(other_description, &same, 1500, "cmd-1").unwrap(),
            false
        );
        let split_amounts = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":100,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        assert_eq!(
            source_matches(split_amounts, &same, 1500, "cmd-1").unwrap(),
            false
        );
        let other_source = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-2","originalId":""}"#;
        assert_eq!(
            source_matches(other_source, &same, 1500, "cmd-1").unwrap(),
            false
        );
        let reversed_charge = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":"entry-1"}"#;
        assert_eq!(
            source_matches(reversed_charge, &same, 1500, "cmd-1").unwrap(),
            false
        );
        let missing_original = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1"}"#;
        assert_eq!(
            source_matches(missing_original, &same, 1500, "cmd-1").unwrap(),
            false
        );
        let missing_method = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"sourceKey":"cmd-1","originalId":""}"#;
        assert_eq!(
            source_matches(missing_method, &same, 1500, "cmd-1").unwrap(),
            false
        );
        let null_fields = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":null,"sourceKey":"cmd-1","originalId":null}"#;
        assert_eq!(
            source_matches(null_fields, &same, 1500, "cmd-1").unwrap(),
            false
        );
        let numeric_fields = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":0,"sourceKey":"cmd-1","originalId":0}"#;
        assert_eq!(
            source_matches(numeric_fields, &same, 1500, "cmd-1").unwrap(),
            false
        );
        let feff_bound = PmsPairChargeTarget {
            description: "\u{FEFF}POS room charge\u{FEFF}".to_owned(),
            ..same.clone()
        };
        let plain = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        assert_eq!(
            source_matches(plain, &feff_bound, 1500, "cmd-1").unwrap(),
            true
        );
        let nel_bound = PmsPairChargeTarget {
            description: "\u{0085}POS room charge".to_owned(),
            ..same.clone()
        };
        let nel_stored = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"\u0085POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        assert_eq!(
            source_matches(nel_stored, &nel_bound, 1500, "cmd-1").unwrap(),
            true
        );
        assert_eq!(
            source_matches(plain, &nel_bound, 1500, "cmd-1").unwrap(),
            false
        );
    }

    #[test]
    fn revoked_or_detached_pair_denies_new_acceptance_but_preserves_durable_history() {
        assert_eq!(
            pair_acceptance(None, None, 2000).unwrap_err(),
            "INSTALLATION_PAIR_NOT_FOUND"
        );
        assert_eq!(
            pair_acceptance(Some("unknown"), None, 2000).unwrap_err(),
            "INSTALLATION_PAIR_NOT_ACTIVE"
        );
        assert_eq!(
            pair_acceptance(Some("proposed"), None, 2000).unwrap_err(),
            "INSTALLATION_PAIR_NOT_ACTIVE"
        );
        assert_eq!(
            pair_acceptance(Some("pending"), None, 2000).unwrap_err(),
            "INSTALLATION_PAIR_NOT_ACTIVE"
        );
        assert_eq!(
            pair_acceptance(Some("suspended"), None, 2000).unwrap_err(),
            "INSTALLATION_PAIR_SUSPENDED"
        );
        assert_eq!(
            pair_acceptance(Some("expired"), None, 2000).unwrap_err(),
            "INSTALLATION_PAIR_EXPIRED"
        );
        assert_eq!(
            pair_acceptance(Some("revoked"), None, 2000).unwrap_err(),
            "INSTALLATION_PAIR_REVOKED"
        );
        assert_eq!(
            pair_acceptance(Some("detached"), None, 2000).unwrap_err(),
            "INSTALLATION_PAIR_DETACHED"
        );
        assert_eq!(pair_acceptance(Some("active"), None, 2000), Ok(()));
        let data_json = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        assert_eq!(
            source_outcome(data_json, &same, 1500, "cmd-1"),
            (ReceiptOutcome::Confirmed, None)
        );
    }

    #[test]
    fn active_pair_past_expiry_denies_new_acceptance() {
        assert_eq!(
            pair_acceptance(Some("active"), Some(1000), 2000).unwrap_err(),
            "INSTALLATION_PAIR_EXPIRED"
        );
        assert_eq!(
            pair_acceptance(Some("active"), Some(2000), 2000).unwrap_err(),
            "INSTALLATION_PAIR_EXPIRED"
        );
        assert_eq!(pair_acceptance(Some("active"), Some(3000), 2000), Ok(()));
        assert_eq!(
            pair_acceptance(Some("revoked"), Some(1000), 2000).unwrap_err(),
            "INSTALLATION_PAIR_REVOKED"
        );
        assert_eq!(
            pair_acceptance(Some("proposed"), Some(1000), 2000).unwrap_err(),
            "INSTALLATION_PAIR_EXPIRED"
        );
        assert_eq!(
            pair_acceptance(Some("proposed"), Some(2000), 2000).unwrap_err(),
            "INSTALLATION_PAIR_EXPIRED"
        );
        assert_eq!(
            pair_acceptance(Some("proposed"), Some(3000), 2000).unwrap_err(),
            "INSTALLATION_PAIR_NOT_ACTIVE"
        );
        assert_eq!(
            pair_acceptance(Some("pending"), Some(1000), 2000).unwrap_err(),
            "INSTALLATION_PAIR_EXPIRED"
        );
        assert_eq!(
            pair_acceptance(Some("suspended"), Some(1000), 2000).unwrap_err(),
            "INSTALLATION_PAIR_SUSPENDED"
        );
    }

    #[test]
    fn pair_gate_rechecks_state_expiry_and_grant_before_posting() {
        let current = "a".repeat(64);
        assert_eq!(
            pair_gate(Some("active"), Some(3000), 2000, &current, &current),
            Ok(())
        );
        assert_eq!(
            pair_gate(
                Some("active"),
                Some(3000),
                2000,
                &"b".repeat(64),
                &current
            ),
            Err("FIELD_SHARING_POLICY_STALE".to_owned())
        );
        assert_eq!(
            pair_gate(Some("revoked"), None, 2000, &current, &current),
            Err("INSTALLATION_PAIR_REVOKED".to_owned())
        );
        assert_eq!(
            pair_gate(Some("detached"), None, 2000, &current, &current),
            Err("INSTALLATION_PAIR_DETACHED".to_owned())
        );
        assert_eq!(
            pair_gate(Some("active"), Some(1000), 2000, &current, &current),
            Err("INSTALLATION_PAIR_EXPIRED".to_owned())
        );
        assert_eq!(
            pair_gate(None, None, 2000, &current, &current),
            Err("INSTALLATION_PAIR_NOT_FOUND".to_owned())
        );
    }

    #[test]
    fn durable_exact_outcome_survives_revoked_pair_but_miss_still_denies() {
        assert_eq!(
            preflight(
                Some((ReceiptOutcome::Confirmed, None)),
                Err("INSTALLATION_PAIR_REVOKED".to_owned())
            ),
            Ok(Some((ReceiptOutcome::Confirmed, None)))
        );
        assert_eq!(
            preflight(
                Some((ReceiptOutcome::Conflicted, Some(CONFLICTED.to_owned()))),
                Err("FIELD_SHARING_POLICY_STALE".to_owned())
            ),
            Ok(Some((
                ReceiptOutcome::Conflicted,
                Some(CONFLICTED.to_owned())
            )))
        );
        assert_eq!(
            preflight(
                Some((
                    ReceiptOutcome::Denied,
                    Some(cross_company_forbidden().code.to_owned())
                )),
                Ok(())
            ),
            Ok(Some((
                ReceiptOutcome::Denied,
                Some(cross_company_forbidden().code.to_owned())
            )))
        );
        assert_eq!(
            preflight(None, Err("INSTALLATION_PAIR_REVOKED".to_owned())),
            Err("INSTALLATION_PAIR_REVOKED".to_owned())
        );
        assert_eq!(
            preflight(None, Err(UNAVAILABLE.to_owned())),
            Err(UNAVAILABLE.to_owned())
        );
        assert_eq!(preflight(None, Ok(())), Ok(None));
        assert_eq!(
            source_outcome("not json", &bound(), 1500, "cmd-1"),
            (ReceiptOutcome::Denied, Some(UNAVAILABLE.to_owned()))
        );
        assert_ne!(UNAVAILABLE, "INSTALLATION_PAIR_REVOKED");
    }

    #[test]
    fn only_terminal_outcomes_are_cached_for_replay() {
        assert_eq!(stable(ReceiptOutcome::Confirmed), true);
        assert_eq!(stable(ReceiptOutcome::Conflicted), true);
        assert_eq!(stable(ReceiptOutcome::Denied), false);
        assert_eq!(stable(ReceiptOutcome::Partial), false);
    }

    #[test]
    fn committed_charge_replays_inside_retry_before_gates() {
        let data_json = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        assert_eq!(
            committed_outcome(Some(data_json), &same, 1500, "cmd-1"),
            Some((ReceiptOutcome::Confirmed, None))
        );
        assert_eq!(
            committed_outcome(Some(data_json), &same, 1600, "cmd-1"),
            Some((ReceiptOutcome::Conflicted, Some(CONFLICTED.to_owned())))
        );
        assert_eq!(
            committed_outcome(Some("not json"), &same, 1500, "cmd-1"),
            Some((ReceiptOutcome::Denied, Some(UNAVAILABLE.to_owned())))
        );
        assert_eq!(committed_outcome(None, &same, 1500, "cmd-1"), None);
        assert_eq!(
            stay_gate(
                Some(r#"{"guestAccountId":"account-2","state":"checked_out"}"#),
                "account-2"
            ),
            Err((
                ReceiptOutcome::Denied,
                Some(PAIR_CHARGE_TARGET_MISMATCH.to_owned())
            ))
        );
        assert_eq!(
            pair_acceptance(Some("revoked"), None, 2000).unwrap_err(),
            "INSTALLATION_PAIR_REVOKED"
        );
    }

    #[test]
    fn durable_source_classifies_recovery_outcome() {
        let data_json = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        assert_eq!(
            source_outcome(data_json, &same, 1500, "cmd-1"),
            (ReceiptOutcome::Confirmed, None)
        );
        assert_eq!(
            source_outcome(data_json, &same, 1600, "cmd-1"),
            (
                ReceiptOutcome::Conflicted,
                Some(CONFLICTED.to_owned())
            )
        );
        assert_eq!(
            source_outcome(data_json, &bound(), 1500, "cmd-1"),
            (
                ReceiptOutcome::Conflicted,
                Some(CONFLICTED.to_owned())
            )
        );
        assert_eq!(
            source_outcome("not json", &same, 1500, "cmd-1"),
            (ReceiptOutcome::Denied, Some(UNAVAILABLE.to_owned()))
        );
    }

    #[test]
    fn replay_of_foreign_currency_entry_cannot_reuse_original_outcome() {
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        let foreign = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","currency":"USD","sourceKey":"cmd-1","originalId":""}"#;
        assert_eq!(
            source_matches(foreign, &same, 1500, "cmd-1").unwrap(),
            false
        );
        assert_eq!(
            source_outcome(foreign, &same, 1500, "cmd-1"),
            (
                ReceiptOutcome::Conflicted,
                Some(CONFLICTED.to_owned())
            )
        );
        let thb = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","currency":"THB","sourceKey":"cmd-1","originalId":""}"#;
        assert_eq!(source_matches(thb, &same, 1500, "cmd-1").unwrap(), true);
        let unset = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","currency":"","sourceKey":"cmd-1","originalId":""}"#;
        assert_eq!(
            source_matches(unset, &same, 1500, "cmd-1").unwrap(),
            true
        );
        let null_currency = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","currency":null,"sourceKey":"cmd-1","originalId":""}"#;
        assert_eq!(
            source_matches(null_currency, &same, 1500, "cmd-1").unwrap(),
            false
        );
        let numeric_currency = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","currency":0,"sourceKey":"cmd-1","originalId":""}"#;
        assert_eq!(
            source_matches(numeric_currency, &same, 1500, "cmd-1").unwrap(),
            false
        );
        assert_eq!(
            source_outcome(foreign, &same, 1600, "cmd-1"),
            (
                ReceiptOutcome::Conflicted,
                Some(CONFLICTED.to_owned())
            )
        );
    }

    #[test]
    fn padded_remote_key_still_replays_committed_charge() {
        let explicit = addressed("property-1", "account-2", "stay-2");
        let mut padded = charge_envelope("company-9", "charge_to_room", Some(&explicit));
        padded.command_id = "\u{FEFF}cmd-9001\u{FEFF}".to_owned();
        assert!(padded.validate().is_ok());
        let plain = charge_envelope("company-9", "charge_to_room", Some(&explicit));
        assert_eq!(source_key(&padded), source_key(&plain));
        assert_eq!(
            sha256_hex(source_key(&padded).as_bytes()),
            sha256_hex(source_key(&plain).as_bytes())
        );
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        let stored = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-9001","originalId":""}"#;
        assert_eq!(
            source_matches(stored, &same, 1500, &source_key(&padded)).unwrap(),
            true
        );
        assert_eq!(
            source_matches(stored, &same, 1500, &padded.command_id).unwrap(),
            false
        );
        assert_eq!(
            durable_source_outcome(
                "property-1",
                "company-1",
                "branch-1",
                "company-1",
                Some("branch-1"),
                stored,
                &same,
                1500,
                &source_key(&padded),
            ),
            (ReceiptOutcome::Confirmed, None)
        );
        let rows = vec![(
            "property-2".to_owned(),
            "company-1".to_owned(),
            "branch-1".to_owned(),
            stored.to_owned(),
        )];
        assert_eq!(
            fallback_outcome(
                &rows,
                "company-1",
                Some("branch-1"),
                &same,
                1500,
                &source_key(&padded),
            ),
            Some((ReceiptOutcome::Conflicted, Some(CONFLICTED.to_owned())))
        );
    }

    #[test]
    fn same_command_in_other_branch_conflicts_without_posting() {
        let data_json = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        assert_eq!(
            durable_source_outcome(
                "property-1",
                "company-1",
                "branch-1",
                "company-1",
                Some("branch-1"),
                data_json,
                &same,
                1500,
                "cmd-1"
            ),
            (ReceiptOutcome::Confirmed, None)
        );
        assert_eq!(
            durable_source_outcome(
                "property-2",
                "company-1",
                "branch-1",
                "company-1",
                Some("branch-1"),
                data_json,
                &same,
                1500,
                "cmd-1"
            ),
            (
                ReceiptOutcome::Conflicted,
                Some(CONFLICTED.to_owned())
            )
        );
        let other_branch = PmsPairChargeTarget {
            property_id: "property-2".to_owned(),
            ..same.clone()
        };
        assert_eq!(
            durable_source_outcome(
                "property-1",
                "company-1",
                "branch-1",
                "company-1",
                Some("branch-1"),
                data_json,
                &other_branch,
                1600,
                "cmd-1"
            ),
            (
                ReceiptOutcome::Conflicted,
                Some(CONFLICTED.to_owned())
            )
        );
        assert_ne!(
            charge_identity("company-1", Some("branch-1"), "h", 1500, &same),
            charge_identity("company-1", Some("branch-1"), "h", 1500, &other_branch)
        );
    }

    #[test]
    fn source_in_foreign_property_conflicts_even_when_entry_matches_exactly() {
        let data_json = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        assert_eq!(source_matches(data_json, &same, 1500, "cmd-1").unwrap(), true);
        assert_eq!(
            durable_source_outcome(
                "property-9",
                "company-1",
                "branch-1",
                "company-1",
                Some("branch-1"),
                data_json,
                &same,
                1500,
                "cmd-1"
            ),
            (
                ReceiptOutcome::Conflicted,
                Some(CONFLICTED.to_owned())
            )
        );
    }

    #[test]
    fn durable_entry_in_foreign_company_denies_even_when_entry_matches_exactly() {
        let data_json = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        assert_eq!(source_matches(data_json, &same, 1500, "cmd-1").unwrap(), true);
        assert_eq!(
            durable_source_outcome(
                "property-1",
                "company-2",
                "branch-1",
                "company-1",
                Some("branch-1"),
                data_json,
                &same,
                1500,
                "cmd-1"
            ),
            (
                ReceiptOutcome::Denied,
                Some(cross_company_forbidden().code.to_owned())
            )
        );
        assert_eq!(
            durable_source_outcome(
                "property-9",
                "company-2",
                "branch-1",
                "company-1",
                Some("branch-1"),
                data_json,
                &same,
                1500,
                "cmd-1"
            ),
            (
                ReceiptOutcome::Denied,
                Some(cross_company_forbidden().code.to_owned())
            )
        );
        assert_eq!(
            durable_source_outcome(
                "property-1",
                "company-1",
                "branch-1",
                "company-1",
                Some("branch-1"),
                data_json,
                &same,
                1500,
                "cmd-1"
            ),
            (ReceiptOutcome::Confirmed, None)
        );
    }

    #[test]
    fn durable_entry_in_foreign_branch_denies_even_when_entry_matches_exactly() {
        let data_json = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        assert_eq!(source_matches(data_json, &same, 1500, "cmd-1").unwrap(), true);
        assert_eq!(
            durable_source_outcome(
                "property-1",
                "company-1",
                "branch-2",
                "company-1",
                Some("branch-1"),
                data_json,
                &same,
                1500,
                "cmd-1"
            ),
            (
                ReceiptOutcome::Denied,
                Some(NOT_FOUND.to_owned())
            )
        );
        assert_eq!(
            durable_source_outcome(
                "property-9",
                "company-1",
                "branch-2",
                "company-1",
                Some("branch-1"),
                data_json,
                &same,
                1500,
                "cmd-1"
            ),
            (
                ReceiptOutcome::Denied,
                Some(NOT_FOUND.to_owned())
            )
        );
        assert_eq!(
            durable_source_outcome(
                "property-1",
                "company-1",
                "branch-2",
                "company-1",
                None,
                data_json,
                &same,
                1500,
                "cmd-1"
            ),
            (ReceiptOutcome::Confirmed, None)
        );
        assert_eq!(
            durable_source_outcome(
                "property-1",
                "company-2",
                "branch-2",
                "company-1",
                Some("branch-1"),
                data_json,
                &same,
                1500,
                "cmd-1"
            ),
            (
                ReceiptOutcome::Denied,
                Some(cross_company_forbidden().code.to_owned())
            )
        );
        assert_eq!(
            durable_source_outcome(
                "property-1",
                "company-1",
                "branch-2",
                "company-1",
                Some("branch-1"),
                data_json,
                &same,
                1600,
                "cmd-1"
            ),
            (
                ReceiptOutcome::Denied,
                Some(NOT_FOUND.to_owned())
            )
        );
    }

    #[test]
    fn fallback_prefers_foreign_company_over_same_company_other_property() {
        let data_json = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        let rows = vec![
            (
                "property-2".to_owned(),
                "company-1".to_owned(),
                "branch-1".to_owned(),
                data_json.to_owned(),
            ),
            (
                "property-9".to_owned(),
                "company-2".to_owned(),
                "branch-1".to_owned(),
                data_json.to_owned(),
            ),
        ];
        assert_eq!(
            fallback_outcome(&rows, "company-1", Some("branch-1"), &same, 1500, "cmd-1"),
            Some((
                ReceiptOutcome::Denied,
                Some(cross_company_forbidden().code.to_owned())
            ))
        );
        let mut reversed = rows.clone();
        reversed.reverse();
        assert_eq!(
            fallback_outcome(
                &reversed,
                "company-1",
                Some("branch-1"),
                &same,
                1500,
                "cmd-1"
            ),
            Some((
                ReceiptOutcome::Denied,
                Some(cross_company_forbidden().code.to_owned())
            ))
        );
        assert_eq!(
            fallback_outcome(&rows[..1], "company-1", Some("branch-1"), &same, 1500, "cmd-1"),
            Some((ReceiptOutcome::Conflicted, Some(CONFLICTED.to_owned())))
        );
        assert_eq!(
            fallback_outcome(&[], "company-1", Some("branch-1"), &same, 1500, "cmd-1"),
            None
        );
    }

    #[test]
    fn fallback_prefers_foreign_branch_over_same_company_other_property() {
        let data_json = r#"{"guestAccountId":"account-2","stayId":"stay-2","kind":"charge","description":"POS room charge","net":1500,"service":0,"tax":0,"total":1500,"method":"","sourceKey":"cmd-1","originalId":""}"#;
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        let rows = vec![
            (
                "property-2".to_owned(),
                "company-1".to_owned(),
                "branch-1".to_owned(),
                data_json.to_owned(),
            ),
            (
                "property-1".to_owned(),
                "company-1".to_owned(),
                "branch-2".to_owned(),
                data_json.to_owned(),
            ),
        ];
        assert_eq!(
            fallback_outcome(&rows, "company-1", Some("branch-1"), &same, 1500, "cmd-1"),
            Some((ReceiptOutcome::Denied, Some(NOT_FOUND.to_owned())))
        );
        let mut reversed = rows.clone();
        reversed.reverse();
        assert_eq!(
            fallback_outcome(
                &reversed,
                "company-1",
                Some("branch-1"),
                &same,
                1500,
                "cmd-1"
            ),
            Some((ReceiptOutcome::Denied, Some(NOT_FOUND.to_owned())))
        );
        assert_eq!(
            fallback_outcome(&rows[..1], "company-1", Some("branch-1"), &same, 1500, "cmd-1"),
            Some((ReceiptOutcome::Conflicted, Some(CONFLICTED.to_owned())))
        );
        assert_eq!(
            fallback_outcome(&rows, "company-1", None, &same, 1500, "cmd-1"),
            Some((ReceiptOutcome::Conflicted, Some(CONFLICTED.to_owned())))
        );
        let foreign_company = vec![
            (
                "property-1".to_owned(),
                "company-1".to_owned(),
                "branch-2".to_owned(),
                data_json.to_owned(),
            ),
            (
                "property-9".to_owned(),
                "company-2".to_owned(),
                "branch-1".to_owned(),
                data_json.to_owned(),
            ),
        ];
        assert_eq!(
            fallback_outcome(
                &foreign_company,
                "company-1",
                Some("branch-1"),
                &same,
                1500,
                "cmd-1"
            ),
            Some((
                ReceiptOutcome::Denied,
                Some(cross_company_forbidden().code.to_owned())
            ))
        );
    }

    async fn counted(
        runs: Arc<AtomicUsize>,
        outcome: (ReceiptOutcome, Option<String>),
    ) -> (ReceiptOutcome, Option<String>) {
        runs.fetch_add(1, Ordering::SeqCst);
        outcome
    }

    async fn wait_in_flight(seen: &Arc<Mutex<Seen>>, id: &str) {
        while !lock(seen).in_flight.contains_key(id) {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn blocked_flight_shares_outcome_with_duplicate_without_blocking_other() {
        let seen = Arc::new(Mutex::new(Seen::new()));
        let runs = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(Notify::new());
        let first = tokio::spawn({
            let seen = seen.clone();
            let runs = runs.clone();
            let gate = gate.clone();
            async move {
                flight(
                    &seen,
                    "cmd-blocked",
                    "id-1".to_owned(),
                    async move {
                        runs.fetch_add(1, Ordering::SeqCst);
                        gate.notified().await;
                        (ReceiptOutcome::Confirmed, None)
                    },
                )
                .await
            }
        });
        wait_in_flight(&seen, "cmd-blocked").await;
        let other = tokio::time::timeout(
            Duration::from_secs(5),
            flight(
                &seen,
                "cmd-other",
                "id-2".to_owned(),
                counted(runs.clone(), (ReceiptOutcome::Confirmed, None)),
            ),
        )
        .await
        .expect("other command must not wait on the blocked command");
        assert_eq!(other, (ReceiptOutcome::Confirmed, None));
        let duplicate = tokio::spawn({
            let seen = seen.clone();
            let runs = runs.clone();
            async move {
                flight(
                    &seen,
                    "cmd-blocked",
                    "id-1".to_owned(),
                    counted(runs, (ReceiptOutcome::Confirmed, None)),
                )
                .await
            }
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        gate.notify_waiters();
        let first_outcome = tokio::time::timeout(Duration::from_secs(5), first)
            .await
            .expect("blocked command must finish after gate opens")
            .unwrap();
        let duplicate_outcome = tokio::time::timeout(Duration::from_secs(5), duplicate)
            .await
            .expect("duplicate must finish after gate opens")
            .unwrap();
        assert_eq!(first_outcome, (ReceiptOutcome::Confirmed, None));
        assert_eq!(duplicate_outcome, first_outcome);
        assert_eq!(runs.load(Ordering::SeqCst), 2);
        assert_eq!(lock(&seen).in_flight.len(), 0);
    }

    #[tokio::test]
    async fn flight_with_different_identity_conflicts_without_running() {
        let seen = Arc::new(Mutex::new(Seen::new()));
        let runs = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(Notify::new());
        let first = tokio::spawn({
            let seen = seen.clone();
            let runs = runs.clone();
            let gate = gate.clone();
            async move {
                flight(
                    &seen,
                    "cmd-1",
                    "id-1".to_owned(),
                    async move {
                        runs.fetch_add(1, Ordering::SeqCst);
                        gate.notified().await;
                        (ReceiptOutcome::Confirmed, None)
                    },
                )
                .await
            }
        });
        wait_in_flight(&seen, "cmd-1").await;
        let conflict = tokio::time::timeout(
            Duration::from_secs(5),
            flight(
                &seen,
                "cmd-1",
                "id-2".to_owned(),
                counted(runs.clone(), (ReceiptOutcome::Confirmed, None)),
            ),
        )
        .await
        .expect("conflicting identity must not wait for the blocked command");
        assert_eq!(
            conflict,
            (ReceiptOutcome::Conflicted, Some(CONFLICTED.to_owned()))
        );
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        gate.notify_waiters();
        let first_outcome = tokio::time::timeout(Duration::from_secs(5), first)
            .await
            .expect("first command must finish after gate opens")
            .unwrap();
        assert_eq!(first_outcome, (ReceiptOutcome::Confirmed, None));
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn flight_caches_only_stable_outcomes() {
        let seen = Arc::new(Mutex::new(Seen::new()));
        let runs = Arc::new(AtomicUsize::new(0));
        let denied = flight(
            &seen,
            "cmd-1",
            "id-1".to_owned(),
            counted(
                runs.clone(),
                (ReceiptOutcome::Denied, Some(UNAVAILABLE.to_owned())),
            ),
        )
        .await;
        assert_eq!(
            denied,
            (ReceiptOutcome::Denied, Some(UNAVAILABLE.to_owned()))
        );
        let confirmed = flight(
            &seen,
            "cmd-1",
            "id-1".to_owned(),
            counted(runs.clone(), (ReceiptOutcome::Confirmed, None)),
        )
        .await;
        assert_eq!(confirmed, (ReceiptOutcome::Confirmed, None));
        let replay = flight(
            &seen,
            "cmd-1",
            "id-1".to_owned(),
            counted(
                runs.clone(),
                (ReceiptOutcome::Denied, Some(UNAVAILABLE.to_owned())),
            ),
        )
        .await;
        assert_eq!(replay, confirmed);
        let conflict = flight(
            &seen,
            "cmd-1",
            "id-2".to_owned(),
            counted(runs.clone(), (ReceiptOutcome::Confirmed, None)),
        )
        .await;
        assert_eq!(
            conflict,
            (ReceiptOutcome::Conflicted, Some(CONFLICTED.to_owned()))
        );
        assert_eq!(runs.load(Ordering::SeqCst), 2);
        assert_eq!(lock(&seen).in_flight.len(), 0);
    }

    #[tokio::test]
    async fn flight_completed_cache_is_bounded_and_evicted_entry_reenters() {
        let seen = Arc::new(Mutex::new(Seen::new()));
        let runs = Arc::new(AtomicUsize::new(0));
        for index in 0..=SCOPED_PAIR_COMMAND_SEEN_MAX {
            flight(
                &seen,
                &format!("cmd-{index}"),
                "id".to_owned(),
                counted(runs.clone(), (ReceiptOutcome::Confirmed, None)),
            )
            .await;
        }
        assert_eq!(
            lock(&seen).completed.len(),
            SCOPED_PAIR_COMMAND_SEEN_MAX
        );
        assert_eq!(
            runs.load(Ordering::SeqCst),
            SCOPED_PAIR_COMMAND_SEEN_MAX + 1
        );
        flight(
            &seen,
            &format!("cmd-{SCOPED_PAIR_COMMAND_SEEN_MAX}"),
            "id".to_owned(),
            counted(runs.clone(), (ReceiptOutcome::Confirmed, None)),
        )
        .await;
        assert_eq!(
            runs.load(Ordering::SeqCst),
            SCOPED_PAIR_COMMAND_SEEN_MAX + 1
        );
        flight(
            &seen,
            "cmd-0",
            "id".to_owned(),
            counted(runs.clone(), (ReceiptOutcome::Confirmed, None)),
        )
        .await;
        assert_eq!(
            runs.load(Ordering::SeqCst),
            SCOPED_PAIR_COMMAND_SEEN_MAX + 2
        );
        assert_eq!(lock(&seen).in_flight.len(), 0);
    }

    #[tokio::test]
    async fn dropped_flight_releases_duplicate_to_run() {
        let seen = Arc::new(Mutex::new(Seen::new()));
        let runs = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(Notify::new());
        let first = tokio::spawn({
            let seen = seen.clone();
            let runs = runs.clone();
            let gate = gate.clone();
            async move {
                flight(
                    &seen,
                    "cmd-1",
                    "id-1".to_owned(),
                    async move {
                        runs.fetch_add(1, Ordering::SeqCst);
                        gate.notified().await;
                        (ReceiptOutcome::Confirmed, None)
                    },
                )
                .await
            }
        });
        wait_in_flight(&seen, "cmd-1").await;
        let duplicate = tokio::spawn({
            let seen = seen.clone();
            let runs = runs.clone();
            async move {
                flight(
                    &seen,
                    "cmd-1",
                    "id-1".to_owned(),
                    counted(runs, (ReceiptOutcome::Confirmed, None)),
                )
                .await
            }
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        first.abort();
        let duplicate_outcome = tokio::time::timeout(Duration::from_secs(5), duplicate)
            .await
            .expect("duplicate must run after the first flight is dropped")
            .unwrap();
        assert_eq!(duplicate_outcome, (ReceiptOutcome::Confirmed, None));
        assert_eq!(runs.load(Ordering::SeqCst), 2);
        assert_eq!(lock(&seen).in_flight.len(), 0);
    }

    #[test]
    fn signed_and_explicit_targets_must_agree() {
        let signed_cross = addressed("property-2", "account-1", "stay-1");
        let masked = addressed("property-1", "account-1", "stay-1");
        assert!(resolved_target("POS room charge", Some(&masked)).is_ok());
        assert_eq!(
            check_targets(Some(&signed_cross), Some(&masked)).unwrap_err(),
            transport_invalid().code
        );
        assert_eq!(check_targets(Some(&signed_cross), None), Ok(()));
        assert_eq!(
            check_targets(Some(&signed_cross), Some(&signed_cross.clone())),
            Ok(())
        );
        let signed_same = addressed("property-1", "account-2", "stay-2");
        assert_eq!(
            check_targets(
                Some(&signed_same),
                Some(&addressed("property-1", "account-2", "stay-2"))
            ),
            Ok(())
        );
        assert_eq!(
            check_targets(Some(&signed_same), Some(&masked)).unwrap_err(),
            transport_invalid().code
        );
        assert_eq!(check_targets(None, Some(&masked)), Ok(()));
        assert_eq!(check_targets(None, None), Ok(()));
    }

    fn pool() -> DatabasePool {
        erpx_platform_runtime_server::public::postgres::connect_pool_lazy(
            &erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
                "postgres://erpx_test_admin@127.0.0.1:5432/postgres",
            )
            .unwrap(),
            erpx_platform_runtime_server::public::postgres::PoolLimits::default(),
        )
        .unwrap()
    }

    fn tenant(company: &str) -> PmsPairTenant {
        PmsPairTenant::new(
            pool(),
            PmsGuestAccountActor {
                person_user_ids: vec!["cashier-9".to_owned()],
                board: erpx_pms_server::public::room_board::PmsBoardActor {
                    user_id: "cashier-9".to_owned(),
                    company_id: company.to_owned(),
                    branch_id: Some("branch-3".to_owned()),
                    department_id: None,
                    permissions: vec![
                        "pms.read".to_owned(),
                        "pms.charge.import_pos".to_owned(),
                    ],
                    modules: vec!["pms".to_owned()],
                    expires_at: 9_007_199_254_740_991,
                },
                assignment_id: "assignment-9".to_owned(),
                role: "cashier".to_owned(),
                revision: 3,
                assignment_version: 2,
            },
            "POS room charge".to_owned(),
        )
    }

    fn charge_envelope(
        company: &str,
        kind: &str,
        target: Option<&PairChargeTargetWire>,
    ) -> CommandEnvelope {
        use erpx_identity_access_server::public::field_sharing::ProjectedField;
        use erpx_platform_shared_server::public::RecordId;
        let fields = vec![ProjectedField {
            key: key(),
            value: 1500,
            masked: false,
        }];
        let pair_id = RecordId::new("pair-9").unwrap();
        CommandEnvelope {
            command_id: "cmd-9001".to_owned(),
            pair_id: pair_id.clone(),
            company_id: CompanyId::new(company).unwrap(),
            package_id: "pos".to_owned(),
            kind: kind.to_owned(),
            purpose: "charge".to_owned(),
            payload_hash: charge_payload_hash(
                &pair_id,
                "pos",
                kind,
                "charge",
                &fields,
                target,
            )
            .unwrap(),
            grant_revision: "a".repeat(64),
            prepared_at: 200,
            fields,
            target: None,
        }
    }

    fn owner() -> PmsPairCommandOwner {
        PmsPairCommandOwner::try_new(BTreeMap::from([(
            CompanyId::new("company-9").unwrap(),
            tenant("company-9"),
        )]))
        .unwrap()
    }

    #[tokio::test]
    async fn tenant_dispatch_rejects_empty_and_mismatched_actor_company() {
        assert!(PmsPairCommandOwner::try_new(BTreeMap::new()).is_err());
        let rejected = PmsPairCommandOwner::try_new(BTreeMap::from([(
            CompanyId::new("company-9").unwrap(),
            tenant("company-8"),
        )]));
        assert!(rejected.is_err());
    }

    #[tokio::test]
    async fn configured_company_resolves_any_property_target() {
        let explicit = addressed("property-9", "account-9", "stay-9");
        let (amount, found, resolved) = owner()
            .validate(
                &charge_envelope("company-9", "charge_to_room", Some(&explicit)),
                Some(&explicit),
            )
            .unwrap();
        assert_eq!(amount, 1500);
        assert_eq!(found.actor.board.company_id, "company-9");
        assert_eq!(resolved.property_id, "property-9");
        assert_eq!(resolved.account_id, "account-9");
        assert_eq!(resolved.stay_id, "stay-9");
        assert_eq!(resolved.description, "POS room charge");
    }

    #[tokio::test]
    async fn unconfigured_company_unknown_kind_and_target_mismatch_deny() {
        let explicit = addressed("property-9", "account-9", "stay-9");
        let foreign = charge_envelope("company-8", "charge_to_room", Some(&explicit));
        assert_eq!(
            owner().execute_addressed(&foreign, Some(&explicit)).await,
            (
                ReceiptOutcome::Denied,
                Some(cross_company_forbidden().code.to_owned())
            )
        );
        let unknown = charge_envelope("company-9", "other_kind", Some(&explicit));
        assert_eq!(
            owner().execute_addressed(&unknown, Some(&explicit)).await,
            (
                ReceiptOutcome::Denied,
                Some(transport_invalid().code.to_owned())
            )
        );
        let mismatched = addressed("property-8", "account-9", "stay-9");
        let envelope = charge_envelope("company-9", "charge_to_room", Some(&explicit));
        assert_eq!(
            owner()
                .execute_addressed(&envelope, Some(&mismatched))
                .await,
            (
                ReceiptOutcome::Denied,
                Some(transport_invalid().code.to_owned())
            )
        );
    }

    #[tokio::test]
    async fn wrong_package_and_malformed_grant_revision_deny() {
        let explicit = addressed("property-9", "account-9", "stay-9");
        let denied = (
            ReceiptOutcome::Denied,
            Some(transport_invalid().code.to_owned()),
        );
        let mut wrong_package =
            charge_envelope("company-9", "charge_to_room", Some(&explicit));
        wrong_package.package_id = "pms".to_owned();
        wrong_package.payload_hash = charge_payload_hash(
            &wrong_package.pair_id,
            &wrong_package.package_id,
            &wrong_package.kind,
            &wrong_package.purpose,
            &wrong_package.fields,
            Some(&explicit),
        )
        .unwrap();
        assert_eq!(
            owner()
                .execute_addressed(&wrong_package, Some(&explicit))
                .await,
            denied
        );
        let mut malformed_grant =
            charge_envelope("company-9", "charge_to_room", Some(&explicit));
        malformed_grant.grant_revision = "not-hex".to_owned();
        assert_eq!(
            owner()
                .execute_addressed(&malformed_grant, Some(&explicit))
                .await,
            denied
        );
    }

    #[test]
    fn retryable_transaction_failures_cover_only_transient_sql_states() {
        use erpx_platform_runtime_server::public::postgres::PersistenceError;
        assert_eq!(ATTEMPTS, 4);
        assert_eq!(retryable_state(Some("40001")), true);
        assert_eq!(retryable_state(Some("40P01")), true);
        assert_eq!(retryable_state(Some("55P03")), false);
        assert_eq!(retryable_state(Some("23505")), false);
        assert_eq!(retryable_state(None), false);
        assert_eq!(
            retryable_tx(&PgTransactionError::Persistence(
                PersistenceError::serialization_failure("TEST_SER")
            )),
            true
        );
        assert_eq!(
            retryable_tx(&PgTransactionError::Persistence(PersistenceError::new(
                "POSTGRES_OPERATION_FAILED"
            ))),
            false
        );
        assert_eq!(
            retryable_tx(&PgTransactionError::Business(transport_invalid())),
            false
        );
    }

    #[tokio::test]
    async fn recorded_returns_cached_receipt_only_for_exact_identity() {
        let explicit = addressed("property-9", "account-9", "stay-9");
        let envelope = charge_envelope("company-9", "charge_to_room", Some(&explicit));
        let owner = owner();
        let (amount, tenant, resolved) = owner
            .validate(&envelope, Some(&explicit))
            .unwrap();
        let identity = charge_identity(
            envelope.company_id.as_str(),
            tenant.actor.board.branch_id.as_deref(),
            &envelope.payload_hash,
            amount,
            &resolved,
        );
        {
            let mut seen = lock(&owner.seen);
            seen.completed.insert(
                envelope.command_id.clone(),
                (identity, ReceiptOutcome::Confirmed, None),
            );
            seen.order.push_back(envelope.command_id.clone());
        }
        assert_eq!(
            owner.recorded(&envelope, Some(&explicit)).await,
            Some((ReceiptOutcome::Confirmed, None))
        );
        let mut tampered = charge_envelope("company-9", "charge_to_room", Some(&explicit));
        tampered.fields[0].value = 1600;
        tampered.payload_hash = charge_payload_hash(
            &tampered.pair_id,
            &tampered.package_id,
            &tampered.kind,
            &tampered.purpose,
            &tampered.fields,
            Some(&explicit),
        )
        .unwrap();
        assert_eq!(
            owner.recorded(&tampered, Some(&explicit)).await,
            Some((
                ReceiptOutcome::Conflicted,
                Some(CONFLICTED.to_owned())
            ))
        );
        let foreign = charge_envelope("company-8", "charge_to_room", Some(&explicit));
        assert_eq!(owner.recorded(&foreign, Some(&explicit)).await, None);
        let mut bad_hash = charge_envelope("company-9", "charge_to_room", Some(&explicit));
        bad_hash.payload_hash = "b".repeat(64);
        assert_eq!(owner.recorded(&bad_hash, Some(&explicit)).await, None);
        let unknown_kind = charge_envelope("company-9", "other_kind", Some(&explicit));
        assert_eq!(owner.recorded(&unknown_kind, Some(&explicit)).await, None);
    }
}
