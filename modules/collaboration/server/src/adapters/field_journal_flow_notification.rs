//! Collaboration-owned immutable assignment notification image. The enclosing
//! native Field-cost journal command retains current source/recipient/Workflow authority.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);
/// Largest JS safe integer; the native fence bounds aggregate versions and
/// timestamps to this range (migration 1097).
const MAX_SAFE: i64 = 9_007_199_254_740_991;
const IMAGES_SQL: &str = "SELECT to_jsonb(n) FROM staff_notifications n WHERE id=$1 OR(user_id=$2 AND record_type='journal' AND record_id=$3 AND record_version=$4 AND message=$5) ORDER BY id LIMIT 3 FOR SHARE";
const INSERT_SQL: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at)VALUES($1,$2,$3,'journal',$4,$5,$6,$7) ON CONFLICT DO NOTHING";
const LOCK_SQL: &str = "LOCK TABLE staff_notifications,inbox_events,inbox_deliveries IN ROW EXCLUSIVE MODE";
const SET_CONFIG_SQL: &str = "SELECT set_config('erpx.field_journal_flow_notice',$1,true)";
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_JOURNAL_FLOW_NOTICE_CHANGED",
        "The current journal responsibility notification changed.",
    )
    .into()
}
async fn unit(c: &mut PgConnection) -> Result<Unit, Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("COLLABORATION_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
pub struct FieldJournalFlowNotice<'a> {
    pub id: &'a str,
    pub company: &'a str,
    pub recipient: &'a str,
    pub journal: &'a str,
    pub version: i64,
    pub message: &'a str,
    pub now: i64,
}
pub struct RetainedFieldJournalFlowNotice {
    unit: Unit,
    id: String,
    recipient: String,
    journal: String,
    version: i64,
    message: String,
    expected: Vec<Value>,
}
impl RetainedFieldJournalFlowNotice {
    async fn images(&self, c: &mut PgConnection) -> Result<Vec<Value>, Error> {
        Ok(sqlx::query_scalar(IMAGES_SQL).bind(&self.id).bind(&self.recipient).bind(&self.journal).bind(self.version).bind(&self.message).fetch_all(c).await?)
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit || self.images(c).await? != self.expected {
            return Err(changed());
        }
        Ok(())
    }
}
fn valid_notice(f: &FieldJournalFlowNotice<'_>) -> bool {
    ![f.id, f.company, f.recipient, f.journal, f.message]
        .iter()
        .any(|s| s.is_empty())
        && (1..=MAX_SAFE).contains(&f.version)
        && (0..=MAX_SAFE).contains(&f.now)
}
/// The exact `staff_notifications` row image (all nine columns, `read_at`
/// null on insert) that the deferred fence marker must match.
fn expected_notice(f: &FieldJournalFlowNotice<'_>) -> Value {
    json!({"id":f.id,"company_id":f.company,"user_id":f.recipient,"record_type":"journal","record_id":f.journal,"record_version":f.version,"message":f.message,"created_at":f.now,"read_at":null})
}
pub async fn stage_field_journal_flow_notice(
    c: &mut PgConnection,
    f: FieldJournalFlowNotice<'_>,
) -> Result<RetainedFieldJournalFlowNotice, Error> {
    if !valid_notice(&f) {
        return Err(changed());
    }
    let mut retained = RetainedFieldJournalFlowNotice {
        unit: unit(c).await?,
        id: f.id.into(),
        recipient: f.recipient.into(),
        journal: f.journal.into(),
        version: f.version,
        message: f.message.into(),
        expected: Vec::new(),
    };
    let before = retained.images(c).await?;
    if before.len() > 1
        || before.iter().any(|n| {
            n["company_id"] != f.company
                || n["user_id"] != f.recipient
                || n["record_type"] != "journal"
                || n["record_id"] != f.journal
                || n["record_version"] != f.version
                || n["message"] != f.message
        })
    {
        return Err(changed());
    }
    let affected=sqlx::query(INSERT_SQL).bind(f.id).bind(f.company).bind(f.recipient).bind(f.journal).bind(f.version).bind(f.message).bind(f.now).execute(&mut *c).await?.rows_affected();
    if affected != u64::from(before.is_empty()) {
        return Err(changed());
    }
    retained.expected = if before.is_empty() {
        vec![expected_notice(&f)]
    } else {
        before
    };
    if affected == 1 {
        let marker = json!({"database":retained.unit.0,"pid":retained.unit.1.to_string(),"xid":retained.unit.2,"started":retained.unit.3,"notice":retained.expected[0]});
        sqlx::query(SET_CONFIG_SQL)
            .bind(marker.to_string())
            .execute(&mut *c)
            .await?;
    }
    retained.require_current(c).await?;
    Ok(retained)
}

pub async fn lock_field_journal_flow_notices(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(changed());
    }
    sqlx::query(LOCK_SQL)
    .execute(c)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice<'a>(
        id: &'a str,
        company: &'a str,
        recipient: &'a str,
        journal: &'a str,
        version: i64,
        message: &'a str,
        now: i64,
    ) -> FieldJournalFlowNotice<'a> {
        FieldJournalFlowNotice {
            id,
            company,
            recipient,
            journal,
            version,
            message,
            now,
        }
    }

    #[test]
    fn field_journal_flow_changed_code_pins_conflict() {
        match changed() {
            PgTransactionError::Business(error) => {
                assert_eq!(error.kind, FailureKind::Conflict);
                assert_eq!(error.code, "FIELD_JOURNAL_FLOW_NOTICE_CHANGED");
                assert_eq!(
                    error.message,
                    "The current journal responsibility notification changed."
                );
            }
            other => panic!("expected business changed error, got {other:?}"),
        }
    }

    #[test]
    fn field_journal_flow_sql_pins_journal_notice_and_locks() {
        assert_eq!(
            IMAGES_SQL,
            "SELECT to_jsonb(n) FROM staff_notifications n WHERE id=$1 OR(user_id=$2 AND record_type='journal' AND record_id=$3 AND record_version=$4 AND message=$5) ORDER BY id LIMIT 3 FOR SHARE"
        );
        assert_eq!(
            INSERT_SQL,
            "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at)VALUES($1,$2,$3,'journal',$4,$5,$6,$7) ON CONFLICT DO NOTHING"
        );
        assert_eq!(
            LOCK_SQL,
            "LOCK TABLE staff_notifications,inbox_events,inbox_deliveries IN ROW EXCLUSIVE MODE"
        );
        // Migration 1097 reads this exact GUC and compares marker->notice
        // against the inserted row.
        assert_eq!(
            SET_CONFIG_SQL,
            "SELECT set_config('erpx.field_journal_flow_notice',$1,true)"
        );
        assert_eq!(MAX_SAFE, 9_007_199_254_740_991);
    }

    #[test]
    fn field_journal_flow_valid_accepts_safe_bounds() {
        let base = notice("n1", "co", "user", "jrn1", 1, "Draft: assigned to you", 0);
        assert!(valid_notice(&base));
        let at_max = notice(
            "n1",
            "co",
            "user",
            "jrn1",
            MAX_SAFE,
            "Draft: assigned to you",
            MAX_SAFE,
        );
        assert!(valid_notice(&at_max));
    }

    #[test]
    fn field_journal_flow_valid_rejects_empty_and_out_of_range() {
        for bad in [
            notice("", "co", "user", "jrn1", 1, "m", 1),
            notice("n1", "", "user", "jrn1", 1, "m", 1),
            notice("n1", "co", "", "jrn1", 1, "m", 1),
            notice("n1", "co", "user", "", 1, "m", 1),
            notice("n1", "co", "user", "jrn1", 1, "", 1),
            notice("n1", "co", "user", "jrn1", 0, "m", 1),
            notice("n1", "co", "user", "jrn1", -1, "m", 1),
            notice("n1", "co", "user", "jrn1", MAX_SAFE + 1, "m", 1),
            notice("n1", "co", "user", "jrn1", 1, "m", -1),
            notice("n1", "co", "user", "jrn1", 1, "m", MAX_SAFE + 1),
        ] {
            assert!(!valid_notice(&bad));
        }
    }

    #[test]
    fn field_journal_flow_expected_image_matches_staff_notification_row() {
        let f = notice(
            "field-journal-flow-notice-cmd1",
            "co",
            "user",
            "jrn1",
            3,
            "Draft: assigned to you",
            42,
        );
        assert_eq!(
            expected_notice(&f),
            json!({"id":"field-journal-flow-notice-cmd1","company_id":"co","user_id":"user","record_type":"journal","record_id":"jrn1","record_version":3,"message":"Draft: assigned to you","created_at":42,"read_at":null})
        );
    }
}
