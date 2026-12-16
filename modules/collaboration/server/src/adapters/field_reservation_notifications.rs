//! Collaboration-owned idempotent notices. Field source retention is mandatory.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use std::future::Future;
type Error = PgTransactionError<BusinessError>;
#[derive(Clone, PartialEq, Eq)]
pub struct FieldReservationNotice {
    pub identity: String,
    pub company_id: String,
    pub user_id: String,
    pub order_id: String,
    pub version: i64,
    pub phase: &'static str,
    pub message: &'static str,
    pub now: i64,
}
pub trait PgFieldReservationNoticeSource: Sync {
    fn notices(&self) -> &[FieldReservationNotice];
    fn require_current(
        &self,
        c: &mut PgConnection,
    ) -> impl Future<Output = Result<(), Error>> + Send;
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_RESERVATION_NOTIFICATION_CHANGED",
        "The original reservation notification changed.",
    )
    .into()
}
const MAX_SAFE: i64 = 9_007_199_254_740_991;
const EXPIRING_MESSAGE: &str = "Stock reservation expires within 24 hours; use, release, or re-reserve it from the source work";
const EXPIRED_MESSAGE: &str = "Stock reservation expired and no longer protects availability; re-reserve or correct the source work";
fn message_for_phase(phase: &str) -> Option<&'static str> {
    match phase {
        "expiring" => Some(EXPIRING_MESSAGE),
        "expired" => Some(EXPIRED_MESSAGE),
        _ => None,
    }
}
fn notice_is_valid(n: &FieldReservationNotice) -> bool {
    message_for_phase(n.phase).is_some_and(|message| message == n.message)
        && (1..=MAX_SAFE).contains(&n.version)
        && (0..=MAX_SAFE).contains(&n.now)
        && n.identity.starts_with("field:")
}
fn existing_version_acceptable(actual: Option<i64>, current: i64) -> bool {
    actual.is_some_and(|v| v >= 1 && v <= current)
}
async fn image(c: &mut PgConnection, id: &str) -> Result<Value, Error> {
    sqlx::query_scalar("SELECT jsonb_build_array(to_jsonb(n),to_jsonb(e),to_jsonb(d)) FROM staff_notifications n JOIN inbox_events e ON e.id='legacy:'||n.id AND e.company_id=n.company_id JOIN inbox_deliveries d ON d.id=n.id AND d.event_id=e.id WHERE n.id=$1 FOR SHARE OF n,e,d").bind(id).fetch_optional(c).await?.ok_or_else(changed)
}
async fn unit(c: &mut PgConnection) -> Result<(String, i32, String, String), Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(changed());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
pub struct RetainedFieldReservationNotices {
    unit: (String, i32, String, String),
    pub inserted: u64,
    images: Vec<(String, Value)>,
}
impl RetainedFieldReservationNotices {
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit {
            return Err(changed());
        }
        for (id, expected) in &self.images {
            if image(c, id).await? != *expected {
                return Err(changed());
            }
        }
        Ok(())
    }
}
pub async fn write_field_reservation_notices<S: PgFieldReservationNoticeSource>(
    c: &mut PgConnection,
    source: &S,
) -> Result<RetainedFieldReservationNotices, Error> {
    source.require_current(c).await?;
    if !c.is_in_transaction() || source.notices().len() > 100 {
        return Err(changed());
    }
    sqlx::query("SELECT set_config('erpx.notification_runtime','native-rust',true)")
        .execute(&mut *c)
        .await?;
    let unit = unit(c).await?;
    let mut inserted = 0;
    let mut images = Vec::new();
    for n in source.notices() {
        if !notice_is_valid(n) {
            return Err(changed());
        }
        let id: String = sqlx::query_scalar("SELECT 'inventory-reservation-'||$1||'-'||md5($2)")
            .bind(n.phase)
            .bind(&n.identity)
            .fetch_one(&mut *c)
            .await?;
        let added=sqlx::query("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at)VALUES($1,$2,$3,'field_service_order',$4,$5,$6,$7)ON CONFLICT DO NOTHING").bind(&id).bind(&n.company_id).bind(&n.user_id).bind(&n.order_id).bind(n.version).bind(n.message).bind(n.now).execute(&mut *c).await?.rows_affected();
        inserted += added;
        // Existing read/archive state and the original creation clock are retained.
        // A conflicting immutable identity must never count as successful delivery.
        let actual:Option<Value>=sqlx::query_scalar("SELECT to_jsonb(n)-'read_at'-'created_at' FROM staff_notifications n WHERE id=$1 FOR SHARE").bind(&id).fetch_optional(&mut *c).await?;
        let expected = json!({"id":id,"company_id":n.company_id,"user_id":n.user_id,"record_type":"field_service_order","record_id":n.order_id,"record_version":n.version,"message":n.message});
        // An earlier alert is immutable even if the current source version advanced;
        // compare its original envelope to its own bridged event, then its stable IDs.
        let Some(actual) = actual else {
            return Err(changed());
        };
        if actual["id"] != expected["id"]
            || actual["company_id"] != expected["company_id"]
            || actual["user_id"] != expected["user_id"]
            || actual["record_type"] != expected["record_type"]
            || actual["record_id"] != expected["record_id"]
            || actual["message"] != expected["message"]
        {
            return Err(changed());
        }
        let intact:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM staff_notifications n JOIN inbox_events e ON e.id='legacy:'||n.id AND e.company_id=n.company_id JOIN inbox_deliveries d ON d.id=n.id AND d.event_id=e.id WHERE n.id=$1 AND e.event_key=e.id AND e.source_type=n.record_type AND e.source_id=n.record_id AND e.source_version=n.record_version AND e.actor_user_id IS NULL AND e.category='work' AND e.preview=n.message AND e.created_at=n.created_at AND d.company_id=n.company_id AND d.user_id=n.user_id AND d.delivered_at=n.created_at )").bind(&id).fetch_one(&mut *c).await?;
        if !intact {
            return Err(changed());
        }
        let full = image(c, &id).await?;
        if added == 1
            && (actual != expected
                || full[0]["created_at"] != n.now
                || !full[0]["read_at"].is_null()
                || !full[2]["read_at"].is_null()
                || !full[2]["archived_at"].is_null())
        {
            return Err(changed());
        }
        if !existing_version_acceptable(actual["record_version"].as_i64(), n.version) {
            return Err(changed());
        }
        images.push((id, full));
    }
    source.require_current(c).await?;
    Ok(RetainedFieldReservationNotices {
        unit,
        inserted,
        images,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn notice() -> FieldReservationNotice {
        FieldReservationNotice {
            identity: "field:reserved-part:1730000000000:fixture-a".into(),
            company_id: "company".into(),
            user_id: "fixture-a".into(),
            order_id: "issue-order".into(),
            version: 3,
            phase: "expiring",
            message: "Stock reservation expires within 24 hours; use, release, or re-reserve it from the source work",
            now: 1_730_000_000_000,
        }
    }
    fn business_code(error: Error) -> &'static str {
        match error {
            PgTransactionError::Business(error) => error.code,
            PgTransactionError::Persistence(error) => error.code,
        }
    }
    #[test]
    fn field_reservation_message_for_phase_pins_canonical_texts() {
        assert_eq!(message_for_phase("expiring"), Some("Stock reservation expires within 24 hours; use, release, or re-reserve it from the source work"));
        assert_eq!(message_for_phase("expired"), Some("Stock reservation expired and no longer protects availability; re-reserve or correct the source work"));
        assert_eq!(message_for_phase("pending"), None);
        assert_eq!(message_for_phase(""), None);
    }
    #[test]
    fn field_reservation_notice_validation_pins_phases_and_bounds() {
        for (phase, message) in [("expiring", EXPIRING_MESSAGE), ("expired", EXPIRED_MESSAGE)] {
            let n = FieldReservationNotice { phase, message, ..notice() };
            assert!(notice_is_valid(&n), "{phase}");
        }
        for (label, n) in [
            ("version-min", FieldReservationNotice { version: 1, ..notice() }),
            ("version-max", FieldReservationNotice { version: MAX_SAFE, ..notice() }),
            ("now-min", FieldReservationNotice { now: 0, ..notice() }),
            ("now-max", FieldReservationNotice { now: MAX_SAFE, ..notice() }),
        ] {
            assert!(notice_is_valid(&n), "{label}");
        }
        for (label, n) in [
            ("phase-other", FieldReservationNotice { phase: "pending", ..notice() }),
            ("phase-empty", FieldReservationNotice { phase: "", ..notice() }),
            ("version-zero", FieldReservationNotice { version: 0, ..notice() }),
            ("version-negative", FieldReservationNotice { version: -1, ..notice() }),
            ("version-over-max", FieldReservationNotice { version: MAX_SAFE + 1, ..notice() }),
            ("now-negative", FieldReservationNotice { now: -1, ..notice() }),
            ("now-over-max", FieldReservationNotice { now: MAX_SAFE + 1, ..notice() }),
            ("message-crossed-expired", FieldReservationNotice { phase: "expiring", message: EXPIRED_MESSAGE, ..notice() }),
            ("message-crossed-expiring", FieldReservationNotice { phase: "expired", message: EXPIRING_MESSAGE, ..notice() }),
            ("message-empty", FieldReservationNotice { message: "", ..notice() }),
            ("message-arbitrary", FieldReservationNotice { message: "Reservation changed", ..notice() }),
            ("message-trailing-space", FieldReservationNotice { message: "Stock reservation expires within 24 hours; use, release, or re-reserve it from the source work ", ..notice() }),
            ("identity-sales", FieldReservationNotice { identity: "sales:reserved-part:1:fixture-a".into(), ..notice() }),
            ("identity-no-colon", FieldReservationNotice { identity: "field".into(), ..notice() }),
            ("identity-empty", FieldReservationNotice { identity: String::new(), ..notice() }),
        ] {
            assert!(!notice_is_valid(&n), "{label}");
        }
    }
    #[test]
    fn field_reservation_existing_version_allows_earlier_alert_only() {
        assert!(existing_version_acceptable(Some(1), 3));
        assert!(existing_version_acceptable(Some(3), 3));
        assert!(!existing_version_acceptable(Some(0), 3));
        assert!(!existing_version_acceptable(Some(4), 3));
        assert!(!existing_version_acceptable(None, 3));
    }
    #[test]
    fn field_reservation_changed_error_code_is_pinned() {
        assert_eq!(business_code(changed()), "FIELD_RESERVATION_NOTIFICATION_CHANGED");
    }
}
