use crate::pair_command_transport::{
    PAIR_CHARGE_TARGET_MISMATCH, PAIR_CHARGE_TARGET_REQUIRED, PairChargeTargetWire,
    PairCommandOwner, PairOwnerFuture, charge_payload_hash, effective_charge_target, sha256_hex,
};
use erpx_identity_access_server::public::field_sharing::{
    CommandEnvelope, FieldSharingKey, ReceiptOutcome, cross_company_forbidden, transport_invalid,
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

const CONFLICTED: &str = "PAIR_COMMAND_CONFLICTED";
const UNAVAILABLE: &str = "PAIR_DESTINATION_UNAVAILABLE";
const NOT_FOUND: &str = "PMS_NOT_FOUND";

#[derive(Clone, Debug, PartialEq, Eq)]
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

    fn validate(
        &self,
        envelope: &CommandEnvelope,
        target: Option<&PairChargeTargetWire>,
    ) -> Result<(i64, PmsPairChargeTarget), String> {
        let invalid = || transport_invalid().code.to_owned();
        if envelope.kind != crate::pair_command_transport::CHARGE_TO_ROOM_KIND {
            return Err(invalid());
        }
        if envelope.company_id != self.company_id {
            return Err(cross_company_forbidden().code.to_owned());
        }
        let amount = amount(envelope).ok_or_else(invalid)?;
        let effective = effective_charge_target(envelope, target);
        let target = resolved_target(&self.target, effective.as_ref())?;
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
        Ok((amount, target))
    }

    async fn run(
        &self,
        envelope: &CommandEnvelope,
        amount: i64,
        target: &PmsPairChargeTarget,
    ) -> (ReceiptOutcome, Option<String>) {
        let denied = |code: &str| (ReceiptOutcome::Denied, Some(code.to_owned()));
        let existing = sqlx::query_scalar::<_, String>(
            "SELECT r.data_json FROM pms_sources s \
             JOIN pms_records r ON r.id=s.record_id AND r.property_id=s.property_id \
             WHERE s.property_id=$1 AND s.source_key=$2",
        )
        .bind(&target.property_id)
        .bind(&envelope.command_id)
        .fetch_optional(self.pool.raw())
        .await;
        match existing {
            Ok(Some(data_json)) => {
                return match source_matches(&data_json, target, amount) {
                    Ok(true) => (ReceiptOutcome::Confirmed, None),
                    Ok(false) => (ReceiptOutcome::Conflicted, Some(CONFLICTED.to_owned())),
                    Err(()) => denied(UNAVAILABLE),
                };
            }
            Ok(None) => {}
            Err(_) => return denied(UNAVAILABLE),
        }
        let stay = sqlx::query_scalar::<_, String>(
            "SELECT data_json FROM pms_records \
             WHERE property_id=$1 AND id=$2 AND kind='stay'",
        )
        .bind(&target.property_id)
        .bind(&target.stay_id)
        .fetch_optional(self.pool.raw())
        .await;
        match stay {
            Ok(Some(data_json)) => match stay_matches(&data_json, &target.account_id) {
                Ok(true) => {}
                Ok(false) => return denied(PAIR_CHARGE_TARGET_MISMATCH),
                Err(()) => return denied(UNAVAILABLE),
            },
            Ok(None) => return denied(NOT_FOUND),
            Err(_) => return denied(UNAVAILABLE),
        }
        let version = sqlx::query_scalar::<_, i64>(
            "SELECT version FROM pms_properties WHERE id=$1 AND company_id=$2",
        )
        .bind(&target.property_id)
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
            property_id: target.property_id.clone(),
            expected_version: expected,
            input: PmsGuestAccountInput::ChargeImport(PmsChargeImportInput {
                account_id: target.account_id.clone(),
                stay_id: target.stay_id.clone(),
                source_key: envelope.command_id.clone(),
                description: target.description.clone(),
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
        self.execute_addressed(envelope, None)
    }

    fn execute_addressed<'a>(
        &'a self,
        envelope: &'a CommandEnvelope,
        target: Option<&'a PairChargeTargetWire>,
    ) -> PairOwnerFuture<'a> {
        Box::pin(async move {
            let (amount, resolved) = match self.validate(envelope, target) {
                Ok(resolved) => resolved,
                Err(code) => return (ReceiptOutcome::Denied, Some(code)),
            };
            let identity = charge_identity(&envelope.payload_hash, &resolved);
            let mut seen = self.seen.lock().await;
            if let Some((known, outcome, reason)) = seen.get(&envelope.command_id) {
                return if *known == identity {
                    (*outcome, reason.clone())
                } else {
                    (
                        ReceiptOutcome::Conflicted,
                        Some(CONFLICTED.to_owned()),
                    )
                };
            }
            let outcome = self.run(envelope, amount, &resolved).await;
            seen.insert(
                envelope.command_id.clone(),
                (identity, outcome.0, outcome.1.clone()),
            );
            outcome
        })
    }
}

fn resolved_target(
    bound: &PmsPairChargeTarget,
    target: Option<&PairChargeTargetWire>,
) -> Result<PmsPairChargeTarget, String> {
    let Some(target) = target else {
        return Err(PAIR_CHARGE_TARGET_REQUIRED.to_owned());
    };
    target.validate().map_err(|error| error.code.to_owned())?;
    if target.property_id != bound.property_id {
        return Err(PAIR_CHARGE_TARGET_MISMATCH.to_owned());
    }
    Ok(PmsPairChargeTarget {
        property_id: target.property_id.clone(),
        account_id: target.account_id.clone(),
        stay_id: target.stay_id.clone(),
        description: bound.description.clone(),
    })
}

fn charge_identity(payload_hash: &str, target: &PmsPairChargeTarget) -> String {
    serde_json::to_string(&(
        payload_hash,
        &target.property_id,
        &target.account_id,
        &target.stay_id,
    ))
    .unwrap_or_else(|_| payload_hash.to_owned())
}

fn source_matches(data_json: &str, target: &PmsPairChargeTarget, amount: i64) -> Result<bool, ()> {
    let value: serde_json::Value = serde_json::from_str(data_json).map_err(|_| ())?;
    Ok(value.get("guestAccountId").and_then(|item| item.as_str())
        == Some(target.account_id.as_str())
        && value.get("stayId").and_then(|item| item.as_str()) == Some(target.stay_id.as_str())
        && value.get("total").and_then(|item| item.as_i64()) == Some(amount)
        && value.get("net").and_then(|item| item.as_i64()) == Some(amount))
}

fn stay_matches(data_json: &str, account_id: &str) -> Result<bool, ()> {
    let value: serde_json::Value = serde_json::from_str(data_json).map_err(|_| ())?;
    let state = value.get("state").and_then(|item| item.as_str());
    Ok(
        value.get("guestAccountId").and_then(|item| item.as_str()) == Some(account_id)
            && matches!(state, Some("reserved") | Some("in_house")),
    )
}

fn key() -> FieldSharingKey {
    let publications = crate::pair_command_transport::charge_to_room_field_publications();
    publications[0].key.clone()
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
            resolved_target(&bound(), None).unwrap_err(),
            PAIR_CHARGE_TARGET_REQUIRED
        );
        assert_eq!(
            charge_identity("a".repeat(64).as_str(), &bound()),
            charge_identity("a".repeat(64).as_str(), &bound())
        );
    }

    #[test]
    fn addressed_charge_resolves_within_bound_property() {
        let resolved = resolved_target(
            &bound(),
            Some(&addressed("property-1", "account-2", "stay-2")),
        )
        .unwrap();
        assert_eq!(resolved.property_id, "property-1");
        assert_eq!(resolved.account_id, "account-2");
        assert_eq!(resolved.stay_id, "stay-2");
        assert_eq!(resolved.description, "POS room charge");
        assert_ne!(
            charge_identity("h", &resolved),
            charge_identity("h", &bound())
        );
        assert_eq!(
            resolved_target(
                &bound(),
                Some(&addressed("property-1", "account-1", "stay-1"))
            )
            .unwrap(),
            bound()
        );
    }

    #[test]
    fn addressed_charge_to_other_property_is_denied_not_rerouted() {
        assert_eq!(
            resolved_target(
                &bound(),
                Some(&addressed("property-2", "account-1", "stay-1"))
            )
            .unwrap_err(),
            PAIR_CHARGE_TARGET_MISMATCH
        );
        assert_eq!(
            resolved_target(
                &bound(),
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
    fn durable_source_entry_must_match_resolved_target() {
        let data_json =
            r#"{"guestAccountId":"account-2","stayId":"stay-2","net":1500,"total":1500}"#;
        let same = PmsPairChargeTarget {
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
            ..bound()
        };
        assert_eq!(source_matches(data_json, &same, 1500).unwrap(), true);
        assert_eq!(source_matches(data_json, &same, 1600).unwrap(), false);
        assert_eq!(source_matches(data_json, &bound(), 1500).unwrap(), false);
        assert_eq!(source_matches("not json", &same, 1500), Err(()));
        assert_eq!(
            source_matches(r#"{"guestAccountId":"account-2"}"#, &same, 1500).unwrap(),
            false
        );
    }
}
