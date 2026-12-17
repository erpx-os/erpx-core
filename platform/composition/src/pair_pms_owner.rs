use crate::pair_command_transport::{PairCommandOwner, PairOwnerFuture, sha256_hex};
use erpx_identity_access_server::public::field_sharing::{
    CommandEnvelope, FieldSharingKey, ReceiptOutcome, command_payload_hash, cross_company_forbidden,
    transport_invalid,
};
use erpx_pms_server::public::guest_account::{
    PgPmsGuestAccountRepository, PmsChargeImportInput, PmsGuestAccountActor,
    PmsGuestAccountCommand, PmsGuestAccountInput, PmsGuestAccountOperation, pms_guest_account,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{CommandKey, CompanyId};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex;

const KIND: &str = "charge_to_room";
const CONFLICTED: &str = "PAIR_COMMAND_CONFLICTED";
const UNAVAILABLE: &str = "PAIR_DESTINATION_UNAVAILABLE";
const NOT_FOUND: &str = "PMS_NOT_FOUND";

#[derive(Clone, Debug)]
pub struct PmsPairChargeTarget {
    pub property_id: String,
    pub account_id: String,
    pub stay_id: String,
    pub description: String,
}

pub struct PmsPairCommandOwner {
    pool: DatabasePool,
    company_id: CompanyId,
    actor: PmsGuestAccountActor,
    target: PmsPairChargeTarget,
    seen: Arc<Mutex<BTreeMap<String, (String, ReceiptOutcome, Option<String>)>>>,
}

impl PmsPairCommandOwner {
    pub fn new(
        pool: DatabasePool,
        company_id: CompanyId,
        actor: PmsGuestAccountActor,
        target: PmsPairChargeTarget,
    ) -> Self {
        Self {
            pool,
            company_id,
            actor,
            target,
            seen: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    fn validate(&self, envelope: &CommandEnvelope) -> Result<i64, String> {
        let invalid = || transport_invalid().code.to_owned();
        if envelope.kind != KIND {
            return Err(invalid());
        }
        if envelope.company_id != self.company_id {
            return Err(cross_company_forbidden().code.to_owned());
        }
        let recomputed = command_payload_hash(
            &envelope.pair_id,
            &envelope.package_id,
            &envelope.kind,
            &envelope.purpose,
            &envelope.fields,
        )
        .map_err(|_| invalid())?;
        if recomputed != envelope.payload_hash {
            return Err(invalid());
        }
        amount(envelope).ok_or_else(invalid)
    }

    async fn run(&self, envelope: &CommandEnvelope, amount: i64) -> (ReceiptOutcome, Option<String>) {
        let denied = |code: &str| (ReceiptOutcome::Denied, Some(code.to_owned()));
        let existing = sqlx::query(
            "SELECT record_id FROM pms_sources WHERE property_id=$1 AND source_key=$2",
        )
        .bind(&self.target.property_id)
        .bind(&envelope.command_id)
        .fetch_optional(self.pool.raw())
        .await;
        match existing {
            Ok(Some(_)) => return (ReceiptOutcome::Confirmed, None),
            Ok(None) => {}
            Err(_) => return denied(UNAVAILABLE),
        }
        let version = sqlx::query_scalar::<_, i64>(
            "SELECT version FROM pms_properties WHERE id=$1 AND company_id=$2",
        )
        .bind(&self.target.property_id)
        .bind(self.company_id.as_str())
        .fetch_optional(self.pool.raw())
        .await;
        let expected = match version {
            Ok(Some(version)) => version,
            Ok(None) => return denied(NOT_FOUND),
            Err(_) => return denied(UNAVAILABLE),
        };
        let key = match CommandKey::new(format!(
            "pair-charge:{}",
            sha256_hex(envelope.command_id.as_bytes())
        )) {
            Ok(key) => key,
            Err(_) => return denied(transport_invalid().code),
        };
        let command = PmsGuestAccountCommand {
            operation: PmsGuestAccountOperation::ChargeImport,
            property_id: self.target.property_id.clone(),
            expected_version: expected,
            input: PmsGuestAccountInput::ChargeImport(PmsChargeImportInput {
                account_id: self.target.account_id.clone(),
                stay_id: self.target.stay_id.clone(),
                source_key: envelope.command_id.clone(),
                description: self.target.description.clone(),
                net: amount,
                service: 0,
                tax: 0,
                total: amount,
            }),
        };
        let mut tx = match self.pool.raw().begin().await {
            Ok(tx) => tx,
            Err(_) => return denied(UNAVAILABLE),
        };
        if sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .is_err()
        {
            return denied(UNAVAILABLE);
        }
        let mut repository = PgPmsGuestAccountRepository::new(&mut tx);
        let result = pms_guest_account(
            &self.actor,
            &key,
            &command,
            &mut repository,
            now_millis(),
        )
        .await;
        drop(repository);
        match result {
            Ok(_) => match tx.commit().await {
                Ok(()) => (ReceiptOutcome::Confirmed, None),
                Err(_) => denied(UNAVAILABLE),
            },
            Err(PgTransactionError::Business(error)) => denied(error.code),
            Err(PgTransactionError::Persistence(_)) => denied(UNAVAILABLE),
        }
    }
}

impl PairCommandOwner for PmsPairCommandOwner {
    fn execute<'a>(&'a self, envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
        Box::pin(async move {
            let amount = match self.validate(envelope) {
                Ok(amount) => amount,
                Err(code) => return (ReceiptOutcome::Denied, Some(code)),
            };
            let mut seen = self.seen.lock().await;
            if let Some((hash, outcome, reason)) = seen.get(&envelope.command_id) {
                return if *hash == envelope.payload_hash {
                    (*outcome, reason.clone())
                } else {
                    (
                        ReceiptOutcome::Conflicted,
                        Some(CONFLICTED.to_owned()),
                    )
                };
            }
            let outcome = self.run(envelope, amount).await;
            seen.insert(
                envelope.command_id.clone(),
                (envelope.payload_hash.clone(), outcome.0, outcome.1.clone()),
            );
            outcome
        })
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
