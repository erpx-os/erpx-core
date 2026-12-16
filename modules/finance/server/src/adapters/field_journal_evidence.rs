//! Finance-owned metadata CAS for supporting documents of a Field journal.
//! It changes only version/updated_at and retains the exact ledger source row.
use crate::public::FinanceActor;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use std::future::Future;
type Error = PgTransactionError<BusinessError>;
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
const FIELD_JOURNAL_SOURCE_TYPE: &str = "field_service_parts";
fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_TARGET_CHANGED",
        "The journal changed before evidence was bound.",
    )
}
async fn unit(c: &mut PgConnection) -> Result<(String, i32, String, String), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_EVIDENCE_TRANSACTION_REQUIRED").into());
    }
    let level: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if level != "serializable" {
        return Err(PersistenceError::new("FINANCE_EVIDENCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
async fn row(c: &mut PgConnection, company: &CompanyId, id: &str) -> Result<Value, Error> {
    let value:Option<Option<Value>>=sqlx::query_scalar("SELECT CASE WHEN octet_length(to_jsonb(j)::text)<=2097152 THEN to_jsonb(j) END FROM finance_journals j WHERE j.id=$1 AND j.company_id=$2 FOR SHARE OF j").bind(id).bind(company.as_str()).fetch_optional(c).await?;
    value.flatten().ok_or_else(|| changed().into())
}
/// The compiled outer composition owns current IAM/Company permission checks.
/// This is the same owner-port boundary as native Finance journal review; no
/// Identity adapter or foreign table enters the Finance crate.
pub trait PgFieldJournalEvidenceAuthority: Send {
    fn current(
        &mut self,
        c: &mut PgConnection,
    ) -> impl Future<Output = Result<FinanceActor, Error>> + Send;
}
/// Retained TS parity: the bind step advances `expected + 1` only for the
/// exact field-parts journal at that version, with both timestamps inside
/// the safe-integer range (`Number.MAX_SAFE_INTEGER` in the TS transport).
fn next_version(before: &Value, expected: i64, now: i64) -> Option<i64> {
    if before["source_type"] != FIELD_JOURNAL_SOURCE_TYPE
        || before["version"].as_i64() != Some(expected)
        || expected < 1
        || !(0..=MAX_SAFE_INTEGER).contains(&now)
    {
        return None;
    }
    expected.checked_add(1).filter(|n| *n <= MAX_SAFE_INTEGER)
}
fn after_image(before: &Value, version: i64, now: i64) -> Value {
    let mut after = before.clone();
    after["version"] = json!(version);
    after["updated_at"] = json!(now);
    after
}
fn same_actor(a: &FinanceActor, b: &FinanceActor) -> bool {
    a.holding_id == b.holding_id
        && a.company_id == b.company_id
        && a.user_id == b.user_id
        && a.assignment_id == b.assignment_id
}
pub struct PreparedFieldJournalEvidenceVersion {
    actor: FinanceActor,
    unit: (String, i32, String, String),
    company: CompanyId,
    id: String,
    before: Value,
    after: Value,
    version: i64,
    now: i64,
}
pub async fn prepare_field_journal_evidence_version<A: PgFieldJournalEvidenceAuthority>(
    c: &mut PgConnection,
    authority: &mut A,
    id: &str,
    expected: i64,
    now: i64,
) -> Result<PreparedFieldJournalEvidenceVersion, Error> {
    let actor = authority.current(c).await?;
    let company = actor.company_id.clone();
    let unit = unit(c).await?;
    let before = row(c, &company, id).await?;
    let version = next_version(&before, expected, now).ok_or_else(changed)?;
    let after = after_image(&before, version, now);
    Ok(PreparedFieldJournalEvidenceVersion {
        actor,
        unit,
        company,
        id: id.into(),
        before,
        after,
        version,
        now,
    })
}
impl PreparedFieldJournalEvidenceVersion {
    pub fn version(&self) -> i64 {
        self.version
    }
    pub async fn apply<A: PgFieldJournalEvidenceAuthority>(
        &self,
        c: &mut PgConnection,
        authority: &mut A,
    ) -> Result<(), Error> {
        if !same_actor(&authority.current(c).await?, &self.actor) {
            return Err(changed().into());
        }
        if unit(c).await? != self.unit || row(c, &self.company, &self.id).await? != self.before {
            return Err(changed().into());
        }
        let expected = self.before["version"].as_i64().ok_or_else(changed)?;
        let count=sqlx::query("UPDATE finance_journals SET version=$1,updated_at=$2 WHERE id=$3 AND company_id=$4 AND version=$5 AND source_type='field_service_parts'").bind(self.version).bind(self.now).bind(&self.id).bind(self.company.as_str()).bind(expected).execute(&mut*c).await?.rows_affected();
        if count != 1 {
            return Err(changed().into());
        }
        self.require_after(c).await
    }
    pub async fn require_after(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit || row(c, &self.company, &self.id).await? != self.after {
            return Err(changed().into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, HoldingId, UserId};

    fn journal(source_type: Value, version: Value) -> Value {
        json!({
            "id": "journal-1",
            "company_id": "company",
            "source_type": source_type,
            "version": version,
            "updated_at": 111,
            "total_minor": 500,
        })
    }
    fn actor(user: &str, holding: &str, company: &str, assignment: &str) -> FinanceActor {
        FinanceActor {
            user_id: UserId::new(user).unwrap(),
            holding_id: HoldingId::new(holding).unwrap(),
            company_id: CompanyId::new(company).unwrap(),
            assignment_id: AssignmentId::new(assignment).unwrap(),
        }
    }

    #[test]
    fn field_journal_evidence_changed_pins_conflict_code() {
        // Retained TS bind refusal: 409 ATTACHMENT_TARGET_CHANGED.
        let error = changed();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "ATTACHMENT_TARGET_CHANGED");
        assert_eq!(
            error.message,
            "The journal changed before evidence was bound."
        );
    }

    #[test]
    fn field_journal_evidence_next_version_pins_cas_bounds() {
        let before = journal(json!("field_service_parts"), json!(3));
        assert_eq!(next_version(&before, 3, 222), Some(4));
        assert_eq!(next_version(&before, 3, 0), Some(4));
        assert_eq!(next_version(&before, 3, MAX_SAFE_INTEGER), Some(4));
        // Stale or foreign source rows never advance.
        assert_eq!(next_version(&before, 2, 222), None);
        assert_eq!(next_version(&before, 4, 222), None);
        let other = journal(json!("manual"), json!(3));
        assert_eq!(next_version(&other, 3, 222), None);
        let missing = journal(Value::Null, Value::Null);
        assert_eq!(next_version(&missing, 3, 222), None);
        // Non-integer stored versions cannot match an i64 expectation.
        let fractional = journal(json!("field_service_parts"), json!(3.5));
        assert_eq!(next_version(&fractional, 3, 222), None);
        // Expected versions start at 1; timestamps stay in the safe range.
        assert_eq!(
            next_version(&journal(json!("field_service_parts"), json!(0)), 0, 222),
            None
        );
        assert_eq!(next_version(&before, 3, -1), None);
        assert_eq!(next_version(&before, 3, MAX_SAFE_INTEGER + 1), None);
        // The successor itself must stay inside the safe range.
        let last = journal(json!("field_service_parts"), json!(MAX_SAFE_INTEGER - 1));
        assert_eq!(
            next_version(&last, MAX_SAFE_INTEGER - 1, 222),
            Some(MAX_SAFE_INTEGER)
        );
        let at_limit = journal(json!("field_service_parts"), json!(MAX_SAFE_INTEGER));
        assert_eq!(next_version(&at_limit, MAX_SAFE_INTEGER, 222), None);
    }

    #[test]
    fn field_journal_evidence_after_image_changes_only_version_and_timestamp() {
        let before = journal(json!("field_service_parts"), json!(3));
        let after = after_image(&before, 4, 222);
        assert_eq!(after["version"], json!(4));
        assert_eq!(after["updated_at"], json!(222));
        // The retained ledger row is otherwise exact.
        assert_eq!(after["source_type"], before["source_type"]);
        assert_eq!(after["total_minor"], before["total_minor"]);
        assert_eq!(after["id"], before["id"]);
        assert_eq!(before["version"], json!(3));
    }

    #[test]
    fn field_journal_evidence_same_actor_requires_every_field() {
        let base = actor("user-1", "holding-1", "company", "assignment-1");
        assert!(same_actor(
            &base,
            &actor("user-1", "holding-1", "company", "assignment-1")
        ));
        assert!(!same_actor(
            &base,
            &actor("user-2", "holding-1", "company", "assignment-1")
        ));
        assert!(!same_actor(
            &base,
            &actor("user-1", "holding-2", "company", "assignment-1")
        ));
        assert!(!same_actor(
            &base,
            &actor("user-1", "holding-1", "other", "assignment-1")
        ));
        assert!(!same_actor(
            &base,
            &actor("user-1", "holding-1", "company", "assignment-2")
        ));
    }
}
