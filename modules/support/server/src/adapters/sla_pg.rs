use crate::adapters::support_command_receipt::{
    SupportCommandReceipt, SupportRequestHash, replay_support_receipt, retain_support_receipt,
    support_request_hash,
};
use crate::application::sla::SlaPorts;
use crate::domain::sla::{
    AlertAcknowledgePlan, AlertSnapshot, ClockAttachPlan, PolicyChangePlan, PolicyCreatePlan,
    PolicySnapshot, PolicyStatus, SlaActor, SlaPolicy, TicketSnapshot, parse_clock,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const POLICY_READ_SQL: &str = "SELECT id,company_id,status,created_by,approved_by,version,policy_json::text FROM support_sla_policies WHERE id=$1 AND company_id=$2";
const TICKET_READ_SQL: &str = "SELECT id,company_id,status,version,sla_policy_id,sla_clock_json::text FROM support_tickets WHERE id=$1 AND company_id=$2";
const ALERT_READ_SQL: &str = "SELECT s.id,s.ticket_id,t.company_id,t.branch_id,t.department_id,s.version,s.acknowledged_by FROM support_sla_alerts s JOIN support_tickets t ON t.id=s.ticket_id WHERE s.id=$1 AND t.company_id=$2";
const POLICY_INSERT_SQL: &str = "INSERT INTO support_sla_policies(id,company_id,name,policy_json,status,created_by,created_at,updated_at) VALUES($1,$2,$3,$4::jsonb,'draft',$5,$6,$7)";
const POLICY_EVENT_SQL: &str = "INSERT INTO support_sla_policy_events(id,policy_id,version,action,actor_id,reason,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)";
const POLICY_UPDATE_SQL: &str = "UPDATE support_sla_policies SET status=$1,approved_by=coalesce($2,approved_by),approved_at=coalesce($3,approved_at),version=version+1,updated_at=$4 WHERE id=$5 AND company_id=$6 AND version=$7";
const TICKET_ATTACH_SQL: &str = "UPDATE support_tickets SET sla_policy_id=$1,sla_policy_version=$2,sla_clock_json=$3::jsonb,version=version+1,updated_at=$4 WHERE id=$5 AND company_id=$6 AND version=$7 AND status='open' AND sla_policy_id IS NULL";
const TICKET_EVENT_SQL: &str = "INSERT INTO support_ticket_events(id,ticket_id,version,action,actor_id,reason,owner_id,due_date,status,created_at,evidence_json) SELECT $1,id,version,'sla-attach',$2,$3,owner_id,due_date,status,updated_at,$4::jsonb FROM support_tickets WHERE id=$5";
const ALERT_UPDATE_SQL: &str = "UPDATE support_sla_alerts SET acknowledged_by=$1,acknowledged_at=$2,reason=$3,version=version+1 WHERE id=$4 AND version=$5 AND acknowledged_by IS NULL";
const POLICY_REVIEWERS_NOTIFICATION: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT DISTINCT $1||m.user_id,p.company_id,m.user_id,'support_policy',p.id,p.version,'Review a proposed working-time resolution policy',p.updated_at FROM support_sla_policies p JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m ON m.company_id=p.company_id AND m.user_id<>p.created_by AND m.scope_kind='holding' AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p2 ON p2.user_id=m.user_id AND p2.company_id=m.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\" FROM hr_engagements) e ON e.person_id=p2.id AND e.company_id=p2.company_id WHERE p.id=$2 AND p2.status='active' AND p2.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) ON CONFLICT DO NOTHING";
const POLICY_UPDATED_NOTIFICATION: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT $1,company_id,created_by,'support_policy',id,version,'SLA policy reviewed: check its current availability',updated_at FROM support_sla_policies WHERE id=$2 ON CONFLICT DO NOTHING";
const TICKET_CLOCK_NOTIFICATION: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT $1,company_id,owner_id,'support_ticket',id,version,'Approved working-time target attached: review the deadline',updated_at FROM support_tickets WHERE id=$2 AND owner_id IS NOT NULL ON CONFLICT DO NOTHING";

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "SUPPORT_SLA_UNAVAILABLE",
            "The Support SLA command is unavailable.",
        ),
    }
}

fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "SUPPORT_SLA_CHANGED",
        "The Support SLA record changed. Reload before retrying.",
    )
    .into()
}

fn policy_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "SUPPORT_POLICY_NOT_FOUND",
        "Policy not found in this Company.",
    )
    .into()
}

fn ticket_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "SUPPORT_TICKET_NOT_FOUND",
        "Ticket not found in this scope.",
    )
    .into()
}

fn alert_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "SUPPORT_ALERT_NOT_FOUND",
        "Target escalation is not available in this scope.",
    )
    .into()
}

fn authorize_check(actor: &SlaActor, manage: bool) -> Result<(), BusinessError> {
    let allowed = if manage {
        actor.permissions.can_manage && actor.permissions.can_read
    } else {
        actor.permissions.can_read
    };
    if allowed {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "SUPPORT_SLA_AUTHORITY_REQUIRED",
            "Current Support SLA authority is required.",
        ))
    }
}

fn parse_policy_status(value: &str) -> Result<PolicyStatus, Error> {
    Ok(match value {
        "draft" => PolicyStatus::Draft,
        "approved" => PolicyStatus::Approved,
        "retired" => PolicyStatus::Retired,
        _ => return Err(changed()),
    })
}

struct ReceiptParts {
    operation: String,
    record_id: String,
    record_type: &'static str,
    version: i64,
    state: String,
}

fn create_parts(plan: &PolicyCreatePlan) -> ReceiptParts {
    ReceiptParts {
        operation: "support.sla.create".to_owned(),
        record_id: plan.id.clone(),
        record_type: "support_sla_policy",
        version: 1,
        state: "draft".to_owned(),
    }
}

fn change_parts(plan: &PolicyChangePlan) -> ReceiptParts {
    ReceiptParts {
        operation: format!("support.sla.{}", plan.action),
        record_id: plan.id.clone(),
        record_type: "support_sla_policy",
        version: plan.version,
        state: plan.status.as_str().to_owned(),
    }
}

fn attach_parts(plan: &ClockAttachPlan) -> ReceiptParts {
    ReceiptParts {
        operation: "support.sla.attach".to_owned(),
        record_id: plan.ticket_id.clone(),
        record_type: "support_ticket",
        version: plan.ticket_version,
        state: "open".to_owned(),
    }
}

fn ack_parts(plan: &AlertAcknowledgePlan) -> ReceiptParts {
    ReceiptParts {
        operation: "support.sla.acknowledge".to_owned(),
        record_id: plan.id.clone(),
        record_type: "support_sla_alert",
        version: plan.version,
        state: "acknowledged".to_owned(),
    }
}

pub struct PgSlaPorts<'c> {
    connection: &'c mut PgConnection,
    assignment_id: String,
    role: String,
    authority_json: String,
    now: i64,
}

impl<'c> PgSlaPorts<'c> {
    pub fn new(
        connection: &'c mut PgConnection,
        assignment_id: impl Into<String>,
        role: impl Into<String>,
        authority_json: impl Into<String>,
        now: i64,
    ) -> Self {
        Self {
            connection,
            assignment_id: assignment_id.into(),
            role: role.into(),
            authority_json: authority_json.into(),
            now,
        }
    }

    async fn retain(
        &mut self,
        actor: &SlaActor,
        key: &str,
        parts: &ReceiptParts,
        input: &Value,
        result: &Value,
    ) -> Result<(), Error> {
        retain_support_receipt(
            self.connection,
            &SupportCommandReceipt {
                key,
                actor_id: &actor.user_id,
                assignment_id: &self.assignment_id,
                role: &self.role,
                company_id: &actor.company_id,
                branch_id: actor.branch_id.as_deref(),
                department_id: actor.department_id.as_deref(),
                operation: &parts.operation,
                record_id: &parts.record_id,
                record_type: parts.record_type,
                aggregate_type: parts.record_type,
                version: parts.version,
                state: &parts.state,
                input,
                result,
                authority_json: &self.authority_json,
                created_at: self.now,
            },
        )
        .await
    }

    async fn load_policy(
        &mut self,
        actor: &SlaActor,
        id: &str,
    ) -> Result<(PolicySnapshot, SlaPolicy), Error> {
        let row = sqlx::query(POLICY_READ_SQL)
            .bind(id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
        let Some(row) = row else {
            return Err(policy_not_found());
        };
        let status_raw: String = row.try_get("status")?;
        let policy_json: String = row.try_get("policy_json")?;
        let policy: SlaPolicy = serde_json::from_str(&policy_json).map_err(|_| {
            Error::from(BusinessError::invalid(
                "SUPPORT_POLICY_INVALID",
                "Provide a valid policy.",
            ))
        })?;
        Ok((
            PolicySnapshot {
                id: row.try_get("id")?,
                company_id: row.try_get("company_id")?,
                status: parse_policy_status(&status_raw)?,
                created_by: row.try_get("created_by")?,
                approved_by: row.try_get("approved_by")?,
                version: row.try_get("version")?,
            },
            policy,
        ))
    }

    async fn load_ticket(&mut self, actor: &SlaActor, id: &str) -> Result<TicketSnapshot, Error> {
        let row = sqlx::query(TICKET_READ_SQL)
            .bind(id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
        let Some(row) = row else {
            return Err(ticket_not_found());
        };
        let clock_json: Option<String> = row.try_get("sla_clock_json")?;
        Ok(TicketSnapshot {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            status: row.try_get("status")?,
            version: row.try_get("version")?,
            sla_policy_id: row.try_get("sla_policy_id")?,
            clock: clock_json.as_deref().map(parse_clock).transpose()?,
        })
    }

    async fn apply_create(
        &mut self,
        actor: &SlaActor,
        key: &str,
        plan: &PolicyCreatePlan,
        input: &Value,
    ) -> Result<Value, Error> {
        sqlx::query(POLICY_INSERT_SQL)
            .bind(&plan.id)
            .bind(&plan.company_id)
            .bind(&plan.name)
            .bind(&plan.policy_json)
            .bind(&plan.created_by)
            .bind(plan.created_at)
            .bind(plan.updated_at)
            .execute(&mut *self.connection)
            .await?;
        sqlx::query(POLICY_EVENT_SQL)
            .bind(format!("support-policy-event-{key}"))
            .bind(&plan.id)
            .bind(1_i64)
            .bind("create")
            .bind(&plan.created_by)
            .bind(&plan.reason)
            .bind(plan.created_at)
            .execute(&mut *self.connection)
            .await?;
        sqlx::query(POLICY_REVIEWERS_NOTIFICATION)
            .bind(format!("support-policy-notice-{key}-"))
            .bind(&plan.id)
            .execute(&mut *self.connection)
            .await?;
        let result = json!({"id": plan.id, "version": 1});
        self.retain(actor, key, &create_parts(plan), input, &result)
            .await?;
        Ok(result)
    }

    async fn apply_change(
        &mut self,
        actor: &SlaActor,
        key: &str,
        plan: &PolicyChangePlan,
        input: &Value,
    ) -> Result<Value, Error> {
        let updated = sqlx::query(POLICY_UPDATE_SQL)
            .bind(plan.status.as_str())
            .bind(plan.approved_by.as_deref())
            .bind(plan.approved_at)
            .bind(plan.event_at)
            .bind(&plan.id)
            .bind(&plan.company_id)
            .bind(plan.version - 1)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
        if updated != 1 {
            return Err(changed());
        }
        sqlx::query(POLICY_EVENT_SQL)
            .bind(format!("support-policy-event-{key}"))
            .bind(&plan.id)
            .bind(plan.version)
            .bind(plan.action)
            .bind(&plan.actor_id)
            .bind(&plan.reason)
            .bind(plan.event_at)
            .execute(&mut *self.connection)
            .await?;
        sqlx::query(POLICY_UPDATED_NOTIFICATION)
            .bind(format!("support-policy-notice-{key}"))
            .bind(&plan.id)
            .execute(&mut *self.connection)
            .await?;
        let result = json!({"id": plan.id, "version": plan.version});
        self.retain(actor, key, &change_parts(plan), input, &result)
            .await?;
        Ok(result)
    }

    async fn apply_attach(
        &mut self,
        actor: &SlaActor,
        key: &str,
        plan: &ClockAttachPlan,
        input: &Value,
    ) -> Result<Value, Error> {
        let updated = sqlx::query(TICKET_ATTACH_SQL)
            .bind(&plan.policy_id)
            .bind(plan.policy_version)
            .bind(&plan.clock_json)
            .bind(plan.event_at)
            .bind(&plan.ticket_id)
            .bind(&plan.company_id)
            .bind(plan.ticket_version - 1)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
        if updated != 1 {
            return Err(changed());
        }
        let evidence = serde_json::to_string(&json!({
            "policyId": plan.policy_id,
            "policyVersion": plan.policy_version,
            "clock": plan.clock_json,
        }))
        .map_err(|_| changed())?;
        sqlx::query(TICKET_EVENT_SQL)
            .bind(format!("support-sla-event-{key}"))
            .bind(&plan.actor_id)
            .bind(&plan.reason)
            .bind(evidence)
            .bind(&plan.ticket_id)
            .execute(&mut *self.connection)
            .await?;
        sqlx::query(TICKET_CLOCK_NOTIFICATION)
            .bind(format!("support-sla-notice-{key}"))
            .bind(&plan.ticket_id)
            .execute(&mut *self.connection)
            .await?;
        let result = json!({"id": plan.ticket_id, "version": plan.ticket_version});
        self.retain(actor, key, &attach_parts(plan), input, &result)
            .await?;
        Ok(result)
    }

    async fn apply_ack(
        &mut self,
        actor: &SlaActor,
        key: &str,
        plan: &AlertAcknowledgePlan,
        input: &Value,
    ) -> Result<Value, Error> {
        let updated = sqlx::query(ALERT_UPDATE_SQL)
            .bind(&plan.actor_id)
            .bind(plan.event_at)
            .bind(&plan.reason)
            .bind(&plan.id)
            .bind(plan.version - 1)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
        if updated != 1 {
            return Err(changed());
        }
        let result = json!({"id": plan.id, "version": plan.version});
        self.retain(actor, key, &ack_parts(plan), input, &result)
            .await?;
        Ok(result)
    }

    async fn load_alert(&mut self, actor: &SlaActor, id: &str) -> Result<AlertSnapshot, Error> {
        let row = sqlx::query(ALERT_READ_SQL)
            .bind(id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
        let Some(row) = row else {
            return Err(alert_not_found());
        };
        Ok(AlertSnapshot {
            id: row.try_get("id")?,
            ticket_id: row.try_get("ticket_id")?,
            company_id: row.try_get("company_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            version: row.try_get("version")?,
            acknowledged_by: row.try_get("acknowledged_by")?,
        })
    }
}

impl SlaPorts for PgSlaPorts<'_> {
    fn now(&self) -> i64 {
        self.now
    }

    async fn authorize(&mut self, actor: &SlaActor, manage: bool) -> Result<(), BusinessError> {
        authorize_check(actor, manage)
    }

    async fn replay(
        &mut self,
        actor: &SlaActor,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &Value,
    ) -> Result<Option<Value>, BusinessError> {
        let hash = support_request_hash(&SupportRequestHash {
            actor_id: &actor.user_id,
            assignment_id: &self.assignment_id,
            role: &self.role,
            company_id: &actor.company_id,
            branch_id: actor.branch_id.as_deref(),
            department_id: actor.department_id.as_deref(),
            operation,
            record_id,
            input,
        });
        replay_support_receipt(
            self.connection,
            key,
            operation,
            &actor.user_id,
            record_id,
            &hash,
        )
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => BusinessError::new(
                FailureKind::Unavailable,
                "SUPPORT_SLA_REPLAY_UNAVAILABLE",
                "The Support SLA command replay is unavailable.",
            ),
        })
    }

    async fn policy(
        &mut self,
        actor: &SlaActor,
        id: &str,
    ) -> Result<(PolicySnapshot, SlaPolicy), BusinessError> {
        self.load_policy(actor, id).await.map_err(business)
    }

    async fn ticket(&mut self, actor: &SlaActor, id: &str) -> Result<TicketSnapshot, BusinessError> {
        self.load_ticket(actor, id).await.map_err(business)
    }

    async fn alert(&mut self, actor: &SlaActor, id: &str) -> Result<AlertSnapshot, BusinessError> {
        self.load_alert(actor, id).await.map_err(business)
    }

    async fn commit_create(
        &mut self,
        actor: &SlaActor,
        key: &str,
        plan: &PolicyCreatePlan,
        input: &Value,
    ) -> Result<Value, BusinessError> {
        self.apply_create(actor, key, plan, input)
            .await
            .map_err(business)
    }

    async fn commit_change(
        &mut self,
        actor: &SlaActor,
        key: &str,
        plan: &PolicyChangePlan,
        input: &Value,
    ) -> Result<Value, BusinessError> {
        self.apply_change(actor, key, plan, input)
            .await
            .map_err(business)
    }

    async fn commit_attach(
        &mut self,
        actor: &SlaActor,
        key: &str,
        plan: &ClockAttachPlan,
        input: &Value,
    ) -> Result<Value, BusinessError> {
        self.apply_attach(actor, key, plan, input)
            .await
            .map_err(business)
    }

    async fn commit_ack(
        &mut self,
        actor: &SlaActor,
        key: &str,
        plan: &AlertAcknowledgePlan,
        input: &Value,
    ) -> Result<Value, BusinessError> {
        self.apply_ack(actor, key, plan, input)
            .await
            .map_err(business)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::sla::SlaPermissions;

    fn actor(can_read: bool, can_manage: bool) -> SlaActor {
        SlaActor {
            user_id: "manager".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            permissions: SlaPermissions {
                can_read,
                can_manage,
            },
            same_person_ids: vec![],
        }
    }

    #[test]
    fn authorize_requires_read_for_reads_and_manage_with_read_for_writes() {
        assert!(authorize_check(&actor(true, true), true).is_ok());
        assert!(authorize_check(&actor(true, false), false).is_ok());
        assert_eq!(
            authorize_check(&actor(true, false), true).unwrap_err().code,
            "SUPPORT_SLA_AUTHORITY_REQUIRED"
        );
        assert_eq!(
            authorize_check(&actor(false, true), true).unwrap_err().code,
            "SUPPORT_SLA_AUTHORITY_REQUIRED"
        );
        assert_eq!(
            authorize_check(&actor(false, false), false).unwrap_err().code,
            "SUPPORT_SLA_AUTHORITY_REQUIRED"
        );
    }

    #[test]
    fn every_read_and_guarded_write_binds_the_company_predicate() {
        for sql in [
            POLICY_READ_SQL,
            TICKET_READ_SQL,
            ALERT_READ_SQL,
            POLICY_UPDATE_SQL,
            TICKET_ATTACH_SQL,
        ] {
            assert!(sql.contains("company_id=$"), "{sql}");
            assert!(!sql.contains('?'), "{sql}");
        }
        assert!(POLICY_READ_SQL.contains("id=$1"));
        assert!(TICKET_ATTACH_SQL.contains("status='open'"));
        assert!(TICKET_ATTACH_SQL.contains("sla_policy_id IS NULL"));
        assert!(POLICY_UPDATE_SQL.contains("version=$7"));
        assert!(ALERT_UPDATE_SQL.contains("acknowledged_by IS NULL"));
        assert!(!ALERT_UPDATE_SQL.contains('?'));
    }

    #[test]
    fn receipt_parts_bind_operation_record_version_and_state() {
        let create = PolicyCreatePlan {
            id: "support-policy-key".into(),
            company_id: "company".into(),
            name: "Standard".into(),
            policy_json: "{}".into(),
            reason: "Draft it".into(),
            created_by: "creator".into(),
            created_at: 10,
            updated_at: 10,
        };
        let parts = create_parts(&create);
        assert_eq!(parts.operation, "support.sla.create");
        assert_eq!(parts.record_id, "support-policy-key");
        assert_eq!(parts.version, 1);
        assert_eq!(parts.state, "draft");

        let change = PolicyChangePlan {
            id: "support-policy-1".into(),
            company_id: "company".into(),
            action: "approve",
            actor_id: "manager".into(),
            status: PolicyStatus::Approved,
            approved_by: Some("manager".into()),
            approved_at: Some(20),
            reason: "Approve it".into(),
            version: 2,
            event_at: 20,
        };
        let parts = change_parts(&change);
        assert_eq!(parts.operation, "support.sla.approve");
        assert_eq!(parts.record_id, "support-policy-1");
        assert_eq!(parts.version, 2);
        assert_eq!(parts.state, "approved");

        let attach = ClockAttachPlan {
            ticket_id: "ticket-1".into(),
            company_id: "company".into(),
            policy_id: "support-policy-1".into(),
            policy_version: 1,
            clock_json: "{}".into(),
            ticket_version: 2,
            reason: "Attach it".into(),
            event_at: 30,
            actor_id: "manager".into(),
        };
        let parts = attach_parts(&attach);
        assert_eq!(parts.operation, "support.sla.attach");
        assert_eq!(parts.record_id, "ticket-1");
        assert_eq!(parts.version, 2);
        assert_eq!(parts.record_type, "support_ticket");

        let ack = AlertAcknowledgePlan {
            id: "support-breach-ticket-1".into(),
            company_id: "company".into(),
            actor_id: "manager".into(),
            reason: "Take it".into(),
            version: 2,
            event_at: 40,
        };
        let parts = ack_parts(&ack);
        assert_eq!(parts.operation, "support.sla.acknowledge");
        assert_eq!(parts.record_id, "support-breach-ticket-1");
        assert_eq!(parts.version, 2);
        assert_eq!(parts.state, "acknowledged");
    }

    #[test]
    fn policy_status_parses_only_retained_values() {
        assert_eq!(parse_policy_status("draft").unwrap(), PolicyStatus::Draft);
        assert_eq!(
            parse_policy_status("approved").unwrap(),
            PolicyStatus::Approved
        );
        assert_eq!(
            parse_policy_status("retired").unwrap(),
            PolicyStatus::Retired
        );
        assert_eq!(
            business(parse_policy_status("archived").unwrap_err()).code,
            "SUPPORT_SLA_CHANGED"
        );
    }
}
