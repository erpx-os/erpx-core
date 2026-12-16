//! Collaboration-owned notification effect. The CRM owner must attest actual
//! persisted source facts, selected authority and recipient in this same unit.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection};
use std::future::Future;

type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);
fn invalid() -> Error {
    PersistenceError::new("CRM_ACTIVITY_NOTIFICATION_INVALID").into()
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "CRM_ACTIVITY_NOTIFICATION_CHANGED",
        "The original CRM activity notification changed.",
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
        return Err(invalid());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
/// Acquire before the enclosing transaction's first snapshot.
pub async fn lock_crm_activity_notifications(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(invalid());
    }
    sqlx::query("LOCK TABLE public.staff_notifications IN ROW EXCLUSIVE MODE")
        .execute(c)
        .await?;
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CrmActivityNotificationFacts {
    pub command_key: String,
    pub company_id: String,
    pub recipient: String,
    pub activity_id: String,
    pub version: i64,
    pub status: String,
    pub updated_at: i64,
}
impl CrmActivityNotificationFacts {
    fn id(&self) -> String {
        format!("crm-activity-notice-{}", self.command_key)
    }
    fn message(&self) -> &'static str {
        if self.status == "open" {
            "CRM activity assigned: review the due date and next action"
        } else {
            "CRM activity outcome recorded"
        }
    }
}
/// Composition supplies facts from the real persisted CRM activity and checks
/// them before/after the effect; these values alone grant no permission.
pub trait PgCrmActivityNotificationSource: Sync {
    fn facts(&self) -> &CrmActivityNotificationFacts;
    fn require_before(
        &self,
        c: &mut PgConnection,
    ) -> impl Future<Output = Result<(), Error>> + Send;
    fn require_after(&self, c: &mut PgConnection)
    -> impl Future<Output = Result<(), Error>> + Send;
}
pub struct PreparedCrmActivityNotification<'a, S: PgCrmActivityNotificationSource> {
    source: &'a S,
    facts: CrmActivityNotificationFacts,
    unit: Unit,
    boundary: ActivityNotificationBoundary,
    expected: serde_json::Value,
    prior: Vec<serde_json::Value>,
}
pub async fn prepare_crm_activity_notification<'a, S: PgCrmActivityNotificationSource>(
    c: &mut PgConnection,
    source: &'a S,
) -> Result<PreparedCrmActivityNotification<'a, S>, Error> {
    let unit = unit(c).await?;
    let boundary = activity_notification_boundary(c).await?;
    let facts = source.facts().clone();
    source.require_before(c).await?;
    if source.facts() != &facts {
        return Err(changed());
    }
    let f = &facts;
    if f.command_key.is_empty()
        || f.company_id.is_empty()
        || f.recipient.is_empty()
        || f.activity_id.is_empty()
        || f.version <= 0
        || !matches!(f.status.as_str(), "open" | "completed" | "cancelled")
    {
        return Err(invalid());
    }
    let expected = serde_json::json!({"id":f.id(),"company_id":f.company_id,"user_id":f.recipient,"record_type":"crm_activity","record_id":f.activity_id,"record_version":f.version,"message":f.message(),"created_at":f.updated_at,"read_at":null});
    let prior = conflicts(c, f).await?;
    if source.facts() != &facts || activity_notification_boundary(c).await? != boundary {
        return Err(changed());
    }
    Ok(PreparedCrmActivityNotification {
        source,
        facts,
        unit,
        boundary,
        expected,
        prior,
    })
}
impl<S: PgCrmActivityNotificationSource> PreparedCrmActivityNotification<'_, S> {
    pub async fn persist(
        self,
        c: &mut PgConnection,
    ) -> Result<RetainedCrmActivityNotification, Error> {
        if unit(c).await? != self.unit
            || activity_notification_boundary(c).await? != self.boundary
            || self.source.facts() != &self.facts
        {
            return Err(changed());
        }
        self.source.require_before(c).await?;
        if self.source.facts() != &self.facts {
            return Err(changed());
        }
        let f = &self.facts;
        if conflicts(c, f).await? != self.prior {
            return Err(changed());
        }
        let inserted = sqlx::query("INSERT INTO public.staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES($1,$2,$3,'crm_activity',$4,$5,$6,$7) ON CONFLICT DO NOTHING")
            .bind(f.id()).bind(&f.company_id).bind(&f.recipient).bind(&f.activity_id).bind(f.version).bind(f.message()).bind(f.updated_at).execute(&mut *c).await?.rows_affected();
        if inserted != u64::from(self.prior.is_empty()) {
            return Err(changed());
        }
        self.source.require_after(c).await?;
        if self.source.facts() != &self.facts
            || activity_notification_boundary(c).await? != self.boundary
        {
            return Err(changed());
        }
        let retained = RetainedCrmActivityNotification {
            unit: self.unit,
            boundary: self.boundary,
            facts: f.clone(),
            expected: if self.prior.is_empty() {
                vec![self.expected]
            } else {
                self.prior
            },
        };
        retained.require_current(c).await?;
        Ok(retained)
    }
}
pub struct RetainedCrmActivityNotification {
    unit: Unit,
    boundary: ActivityNotificationBoundary,
    facts: CrmActivityNotificationFacts,
    expected: Vec<serde_json::Value>,
}
impl RetainedCrmActivityNotification {
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || activity_notification_boundary(c).await? != self.boundary
            || conflicts(c, &self.facts).await? != self.expected
        {
            return Err(changed());
        }
        Ok(())
    }
    /// Revalidate the retained CRM/authority source after later unit effects.
    pub async fn require_current_with_source<S: PgCrmActivityNotificationSource>(
        &self,
        c: &mut PgConnection,
        source: &S,
    ) -> Result<(), Error> {
        if source.facts() != &self.facts {
            return Err(changed());
        }
        source.require_after(c).await?;
        if source.facts() != &self.facts {
            return Err(changed());
        }
        self.require_current(c).await
    }
}
type ActivityNotificationBoundary = (String, String, String, i64);
async fn activity_notification_boundary(
    c: &mut PgConnection,
) -> Result<ActivityNotificationBoundary, Error> {
    let (held,visible,role,session,path,oid):(bool,bool,String,String,String,i64)=sqlx::query_as("SELECT c.relnamespace='public'::regnamespace AND c.relkind IN ('r','p') AND c.relpersistence='p' AND EXISTS(SELECT 1 FROM pg_locks l WHERE l.pid=pg_backend_pid() AND l.locktype='relation' AND l.relation=c.oid AND l.granted AND l.mode IN ('RowExclusiveLock','ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock')),NOT row_security_active(c.oid),current_user::text,session_user::text,current_setting('search_path'),c.oid::bigint FROM pg_class c WHERE c.oid='public.staff_notifications'::regclass").fetch_one(c).await?;
    if !held || !visible {
        return Err(invalid());
    }
    Ok((role, session, path, oid))
}
async fn conflicts(
    c: &mut PgConnection,
    f: &CrmActivityNotificationFacts,
) -> Result<Vec<serde_json::Value>, Error> {
    let rows: Vec<Option<serde_json::Value>> = sqlx::query_scalar("SELECT CASE WHEN octet_length(to_jsonb(n)::text)<=2097152 THEN to_jsonb(n) END FROM public.staff_notifications n WHERE id=$1 OR (user_id=$2 AND record_type='crm_activity' AND record_id=$3 AND record_version=$4 AND message=$5) ORDER BY id LIMIT 3")
        .bind(f.id()).bind(&f.recipient).bind(&f.activity_id).bind(f.version).bind(f.message()).fetch_all(c).await?;
    if rows.len() > 2 {
        return Err(invalid());
    }
    rows.into_iter()
        .map(|row| row.ok_or_else(invalid))
        .collect()
}

/// CRM supplies the real persisted lead and separately retains authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CrmLeadNotificationFacts {
    pub command_key: String,
    pub company_id: String,
    pub recipient: String,
    pub lead_id: String,
    pub version: i64,
    pub updated_at: i64,
}
impl CrmLeadNotificationFacts {
    fn id(&self) -> String {
        format!("crm-notice-{}", self.command_key)
    }
}
const CRM_LEAD_MESSAGE: &str = "CRM handoff changed: review the source and next action";

/// Source implementations attest owner facts; this port grants no authority.
pub trait PgCrmLeadNotificationSource: Sync {
    fn facts(&self) -> &CrmLeadNotificationFacts;
    fn require_before(
        &self,
        c: &mut PgConnection,
    ) -> impl Future<Output = Result<(), Error>> + Send;
    fn require_after(&self, c: &mut PgConnection)
    -> impl Future<Output = Result<(), Error>> + Send;
}
pub struct PreparedCrmLeadNotification<'a, S: PgCrmLeadNotificationSource> {
    source: &'a S,
    facts: CrmLeadNotificationFacts,
    unit: Unit,
    prior: Vec<String>,
}
pub async fn prepare_crm_lead_notification<'a, S: PgCrmLeadNotificationSource>(
    c: &mut PgConnection,
    source: &'a S,
) -> Result<PreparedCrmLeadNotification<'a, S>, Error> {
    let unit = unit(c).await?;
    source.require_before(c).await?;
    let f = source.facts();
    if f.command_key.is_empty()
        || f.company_id.is_empty()
        || f.recipient.is_empty()
        || f.lead_id.is_empty()
        || f.version <= 0
    {
        return Err(invalid());
    }
    let prior = lead_conflicts(c, f).await?;
    Ok(PreparedCrmLeadNotification {
        source,
        facts: f.clone(),
        unit,
        prior,
    })
}
impl<S: PgCrmLeadNotificationSource> PreparedCrmLeadNotification<'_, S> {
    pub async fn persist(self, c: &mut PgConnection) -> Result<RetainedCrmLeadNotification, Error> {
        if unit(c).await? != self.unit {
            return Err(changed());
        }
        if self.source.facts() != &self.facts {
            return Err(changed());
        }
        self.source.require_before(c).await?;
        if self.source.facts() != &self.facts {
            return Err(changed());
        }
        let f = &self.facts;
        if lead_conflicts(c, f).await? != self.prior {
            return Err(changed());
        }
        let inserted = sqlx::query("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES($1,$2,$3,'crm_lead',$4,$5,$6,$7) ON CONFLICT DO NOTHING")
            .bind(f.id()).bind(&f.company_id).bind(&f.recipient).bind(&f.lead_id).bind(f.version).bind(CRM_LEAD_MESSAGE).bind(f.updated_at).execute(&mut *c).await?.rows_affected();
        if inserted != u64::from(self.prior.is_empty()) {
            return Err(changed());
        }
        self.source.require_after(c).await?;
        if self.source.facts() != &self.facts {
            return Err(changed());
        }
        let expected = lead_conflicts(c, f).await?;
        if !self.prior.is_empty() && expected != self.prior {
            return Err(changed());
        }
        if self.prior.is_empty() {
            let exact: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM staff_notifications WHERE id=$1 AND company_id=$2 AND user_id=$3 AND record_type='crm_lead' AND record_id=$4 AND record_version=$5 AND message=$6 AND created_at=$7 AND read_at IS NULL)")
                .bind(f.id()).bind(&f.company_id).bind(&f.recipient).bind(&f.lead_id).bind(f.version).bind(CRM_LEAD_MESSAGE).bind(f.updated_at).fetch_one(&mut *c).await?;
            if !exact || expected.len() != 1 {
                return Err(changed());
            }
        }
        Ok(RetainedCrmLeadNotification {
            unit: self.unit,
            facts: f.clone(),
            expected,
        })
    }
}
pub struct RetainedCrmLeadNotification {
    unit: Unit,
    facts: CrmLeadNotificationFacts,
    expected: Vec<String>,
}
impl RetainedCrmLeadNotification {
    pub async fn require_current<S: PgCrmLeadNotificationSource>(
        &self,
        c: &mut PgConnection,
        source: &S,
    ) -> Result<(), Error> {
        if unit(c).await? != self.unit || source.facts() != &self.facts {
            return Err(changed());
        }
        source.require_after(c).await?;
        if source.facts() != &self.facts || lead_conflicts(c, &self.facts).await? != self.expected {
            return Err(changed());
        }
        Ok(())
    }
}
async fn lead_conflicts(
    c: &mut PgConnection,
    f: &CrmLeadNotificationFacts,
) -> Result<Vec<String>, Error> {
    let rows: Vec<String> = sqlx::query_scalar("SELECT encode(sha256(convert_to(to_jsonb(n)::text,'UTF8')),'hex') FROM staff_notifications n WHERE id=$1 OR (user_id=$2 AND record_type='crm_lead' AND record_id=$3 AND record_version=$4 AND message=$5) ORDER BY id LIMIT 3")
        .bind(f.id()).bind(&f.recipient).bind(&f.lead_id).bind(f.version).bind(CRM_LEAD_MESSAGE).fetch_all(c).await?;
    if rows.len() > 2 {
        return Err(invalid());
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activity_facts(status: &str) -> CrmActivityNotificationFacts {
        CrmActivityNotificationFacts {
            command_key: "key-1".into(),
            company_id: "co".into(),
            recipient: "owner".into(),
            activity_id: "act-1".into(),
            version: 3,
            status: status.into(),
            updated_at: 42,
        }
    }

    #[test]
    fn crm_activity_notice_id_and_messages_match_retained_ts() {
        // Deleted `prepareCrmActivityNotification` bound
        // `crm-activity-notice-${key}` and selected the assigned message
        // only for `status='open'`, the outcome message otherwise.
        let open = activity_facts("open");
        assert_eq!(open.id(), "crm-activity-notice-key-1");
        assert_eq!(
            open.message(),
            "CRM activity assigned: review the due date and next action"
        );
        for status in ["completed", "cancelled"] {
            assert_eq!(
                activity_facts(status).message(),
                "CRM activity outcome recorded"
            );
        }
    }

    #[test]
    fn crm_activity_changed_error_is_conflict_with_stable_code() {
        match changed() {
            PgTransactionError::Business(error) => {
                assert_eq!(error.kind, FailureKind::Conflict);
                assert_eq!(error.code, "CRM_ACTIVITY_NOTIFICATION_CHANGED");
                assert_eq!(
                    error.message,
                    "The original CRM activity notification changed."
                );
            }
            PgTransactionError::Persistence(_) => panic!("expected business error"),
        }
    }

    #[test]
    fn crm_activity_invalid_error_carries_stable_code() {
        match invalid() {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.code, "CRM_ACTIVITY_NOTIFICATION_INVALID");
            }
            PgTransactionError::Business(_) => panic!("expected persistence error"),
        }
    }

    #[test]
    fn crm_activity_lead_notice_id_and_message_match_retained_ts() {
        // Retained native lead statement bound `crm-notice-${command_key}`
        // with this fixed handoff message.
        let lead = CrmLeadNotificationFacts {
            command_key: "key-9".into(),
            company_id: "co".into(),
            recipient: "owner".into(),
            lead_id: "lead-1".into(),
            version: 2,
            updated_at: 7,
        };
        assert_eq!(lead.id(), "crm-notice-key-9");
        assert_eq!(
            CRM_LEAD_MESSAGE,
            "CRM handoff changed: review the source and next action"
        );
    }
}
