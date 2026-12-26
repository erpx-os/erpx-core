//! PostgreSQL owner adapter for every native Work write. All SQL lives here in
//! the owner crate. The caller owns one transaction; this adapter executes the
//! typed kind and writes the command receipt, audit event and outbox event in
//! that same unit (CQRS command side).
use crate::application::owner_write::{OwnerWriteCommand, OwnerWritePort};
use crate::domain::owner_write_registry::{
    WP_CAL_ANNOUNCEMENT_DATES, WP_CAL_ANNOUNCEMENT_STATUS, WP_CAL_ANNOUNCEMENT_UPSERT,
    WP_CAL_APPOINTMENT_CLONE, WP_CAL_APPOINTMENT_STATUS, WP_CAL_APPOINTMENT_UPDATE,
    WP_CAL_APPOINTMENT_UPSERT, WP_CAL_APPOINTMENT_VERSION_BUMP, WP_CAL_ATTENDEE_CLONE,
    WP_CAL_ATTENDEE_DELETE, WP_CAL_ATTENDEE_INSERT, WP_CAL_ATTENDEE_REMINDER_UPDATE,
    WP_CAL_ATTENDEE_RESPONSE_UPDATE, WP_CAL_COMMAND_RECEIPT, WP_CAL_HISTORY_INSERT,
    WP_CAL_OCCURRENCE_EXCEPTION_CANCEL, WP_CAL_OCCURRENCE_EXCEPTION_UPSERT,
    WP_CAL_OCCURRENCE_RESPONSE_UPSERT, WP_CAL_PARTICIPANT_CLONE, WP_CAL_PARTICIPANT_DELETE,
    WP_CAL_PARTICIPANT_INSERT, WP_CAL_REMINDER_DELIVERY_DELETE, WP_CAL_REMINDER_HISTORY_READ,
    WP_CAL_REMINDER_RECEIPT_READ, WP_CAL_SERIES_DELETE, WP_CAL_SERIES_INSERT, WP_CAL_SERIES_UNTIL,
    WP_CAL_SERIES_UPSERT, WP_DAILY_PLAN_READ, WP_DAILY_PLAN_WRITE, WP_PAGE_LAYOUT_RECEIPT_SAVE,
    WP_PAGE_LAYOUT_SAVE, WP_PROJECTION_CHECKPOINT, WP_PROJECTION_RECEIPT,
    WP_INBOX_DELIVERY_NATIVE_OWNED, WP_INBOX_PUBLISH, WP_INBOX_STAFF_NOTIFICATION_READ,
    WP_QUICK_ACCESS_RECEIPT_SAVE, WP_QUICK_ACCESS_SAVE, WP_REMINDER_AUTHORIZATION_INSERT,
    WP_REMINDER_DELIVERY_CLAIM, WP_REMINDER_DELIVERY_UPSERT, WP_WORK_ITEM_UPSERT, reading,
    returning,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{Connection, Database, PgConnection, Postgres, Row, query::Query};

pub type OwnerWriteError = PgTransactionError<BusinessError>;

/// Retained `inbox_event_insert` owner literal with `?` rendered to `$n`.
const INBOX_EVENT_INSERT_SQL: &str = "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(company_id,event_key) DO NOTHING";
/// Retained `inbox_event_by_key` owner literal.
const INBOX_EVENT_BY_KEY_SQL: &str = "SELECT id FROM inbox_events WHERE company_id=$1 AND event_key=$2";
/// Retained `inbox_delivery_insert` owner literal.
const INBOX_DELIVERY_INSERT_SQL: &str = "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(event_id,user_id) DO NOTHING";
/// Retained `inbox_delivery_native_owned` owner literal.
const INBOX_DELIVERY_NATIVE_OWNED_SQL: &str = "SELECT e.source_type,CASE WHEN e.source_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(e.source_type,e.source_id,e.company_id) THEN 1 ELSE 0 END native_owned FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE d.id=$1 AND d.company_id=$2 AND d.user_id=$3";
/// Retained `inbox_staff_notification_read` owner literal.
const STAFF_NOTIFICATION_READ_SQL: &str =
    "UPDATE staff_notifications SET read_at=$1 WHERE id=$2 AND company_id=$3 AND user_id=$4";

type BoundQuery<'q> = Query<'q, Postgres, <Postgres as Database>::Arguments>;

pub struct PgOwnerWrite<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgOwnerWrite<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    fn sql(kind: &str) -> Result<&'static str, BusinessError> {
        Ok(match kind {
            WP_CAL_OCCURRENCE_EXCEPTION_UPSERT => {
                "INSERT INTO calendar_occurrence_exceptions(company_id,appointment_id,occurrence_key,start_local,end_local) VALUES($1,$2,$3,$4,$5) ON CONFLICT(appointment_id,occurrence_key) DO UPDATE SET start_local=excluded.start_local,end_local=excluded.end_local,cancelled=false,version=calendar_occurrence_exceptions.version+1"
            }
            WP_CAL_APPOINTMENT_VERSION_BUMP => {
                "UPDATE calendar_appointments SET version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3"
            }
            WP_CAL_SERIES_UNTIL => {
                "UPDATE calendar_series SET end_kind='until',until_date=$1,occurrence_count=NULL,version=version+1 WHERE appointment_id=$2"
            }
            WP_CAL_APPOINTMENT_CLONE => {
                "INSERT INTO calendar_appointments(id,company_id,branch_id,department_id,organizer_person_id,title,description,starts_at,ends_at,timezone,location,meeting_url,private,guests,status,version,created_by,created_at,updated_at,all_day,start_date,end_date) SELECT $1,company_id,branch_id,department_id,organizer_person_id,title,description,$2,$3,$4,location,meeting_url,private,guests,status,1,created_by,$5,$6,$7,$8,$9 FROM calendar_appointments WHERE id=$10 AND company_id=$11"
            }
            WP_CAL_SERIES_INSERT => {
                "INSERT INTO calendar_series(appointment_id,company_id,frequency,interval_count,weekdays,end_kind,occurrence_count,until_date) VALUES($1,$2,$3,$4,$5,$6,$7,$8)"
            }
            WP_CAL_ATTENDEE_CLONE => {
                "INSERT INTO calendar_attendees(company_id,appointment_id,user_id,person_id,attendance,response,reminder_minutes) SELECT company_id,$1,user_id,person_id,attendance,CASE WHEN attendance='organizer' THEN 'accepted' ELSE 'pending' END,reminder_minutes FROM calendar_attendees WHERE appointment_id=$2 AND company_id=$3"
            }
            WP_CAL_PARTICIPANT_CLONE => {
                "INSERT INTO calendar_appointment_participants(company_id,appointment_id,person_id) SELECT company_id,$1,person_id FROM calendar_appointment_participants WHERE appointment_id=$2 AND company_id=$3"
            }
            WP_CAL_APPOINTMENT_UPDATE => {
                "UPDATE calendar_appointments SET starts_at=$1,ends_at=$2,timezone=$3,start_date=$4,end_date=$5,version=version+1,updated_at=$6 WHERE id=$7 AND company_id=$8"
            }
            WP_CAL_ANNOUNCEMENT_DATES => {
                "UPDATE calendar_announcements SET start_date=$1,end_date=$2,version=version+1,updated_at=$3 WHERE id=$4 AND company_id=$5"
            }
            WP_CAL_APPOINTMENT_UPSERT => {
                "INSERT INTO calendar_appointments(id,company_id,branch_id,department_id,organizer_person_id,title,description,starts_at,ends_at,timezone,location,meeting_url,private,guests,status,version,created_by,created_at,updated_at,all_day,start_date,end_date) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14::jsonb,'scheduled',$15,$16,$17,$18,$19,$20,$21) ON CONFLICT(id) DO UPDATE SET branch_id=excluded.branch_id,department_id=excluded.department_id,organizer_person_id=excluded.organizer_person_id,title=excluded.title,description=excluded.description,starts_at=excluded.starts_at,ends_at=excluded.ends_at,timezone=excluded.timezone,location=excluded.location,meeting_url=excluded.meeting_url,private=excluded.private,guests=excluded.guests,version=excluded.version,updated_at=excluded.updated_at,all_day=excluded.all_day,start_date=excluded.start_date,end_date=excluded.end_date"
            }
            WP_CAL_ATTENDEE_DELETE => {
                "DELETE FROM calendar_attendees WHERE appointment_id=$1 AND company_id=$2"
            }
            WP_CAL_ATTENDEE_INSERT => {
                "INSERT INTO calendar_attendees(company_id,appointment_id,user_id,person_id,attendance,response,reminder_minutes,response_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)"
            }
            WP_CAL_PARTICIPANT_DELETE => {
                "DELETE FROM calendar_appointment_participants WHERE appointment_id=$1 AND company_id=$2"
            }
            WP_CAL_PARTICIPANT_INSERT => {
                "INSERT INTO calendar_appointment_participants(company_id,appointment_id,person_id) VALUES($1,$2,$3)"
            }
            WP_CAL_SERIES_DELETE => {
                "DELETE FROM calendar_series WHERE appointment_id=$1 AND company_id=$2"
            }
            WP_CAL_SERIES_UPSERT => {
                "INSERT INTO calendar_series(appointment_id,company_id,frequency,interval_count,weekdays,end_kind,occurrence_count,until_date) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(appointment_id) DO UPDATE SET frequency=excluded.frequency,interval_count=excluded.interval_count,weekdays=excluded.weekdays,end_kind=excluded.end_kind,occurrence_count=excluded.occurrence_count,until_date=excluded.until_date,version=calendar_series.version+1"
            }
            WP_CAL_OCCURRENCE_RESPONSE_UPSERT => {
                "INSERT INTO calendar_occurrence_responses(company_id,appointment_id,occurrence_key,user_id,response,responded_at) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(appointment_id,occurrence_key,user_id) DO UPDATE SET response=excluded.response,responded_at=excluded.responded_at"
            }
            WP_CAL_ATTENDEE_RESPONSE_UPDATE => {
                "UPDATE calendar_attendees SET response=$1,response_at=$2 WHERE company_id=$3 AND appointment_id=$4 AND user_id=$5"
            }
            WP_CAL_ATTENDEE_REMINDER_UPDATE => {
                "UPDATE calendar_attendees SET reminder_minutes=$1 WHERE company_id=$2 AND appointment_id=$3 AND user_id=$4 RETURNING user_id"
            }
            WP_CAL_REMINDER_DELIVERY_DELETE => {
                "DELETE FROM calendar_reminder_deliveries WHERE company_id=$1 AND appointment_id=$2 AND user_id=$3 AND delivered_at IS NULL"
            }
            WP_CAL_OCCURRENCE_EXCEPTION_CANCEL => {
                "INSERT INTO calendar_occurrence_exceptions(company_id,appointment_id,occurrence_key,cancelled) VALUES($1,$2,$3,true) ON CONFLICT(appointment_id,occurrence_key) DO UPDATE SET cancelled=true,version=calendar_occurrence_exceptions.version+1"
            }
            WP_CAL_APPOINTMENT_STATUS => {
                "UPDATE calendar_appointments SET status=$1,version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4"
            }
            WP_CAL_ANNOUNCEMENT_UPSERT => {
                "INSERT INTO calendar_announcements(id,company_id,branch_id,department_id,title,content,start_date,end_date,status,version,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) ON CONFLICT(id) DO UPDATE SET branch_id=excluded.branch_id,department_id=excluded.department_id,title=excluded.title,content=excluded.content,start_date=excluded.start_date,end_date=excluded.end_date,version=excluded.version,updated_at=excluded.updated_at"
            }
            WP_CAL_ANNOUNCEMENT_STATUS => {
                "UPDATE calendar_announcements SET status=$1,version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4"
            }
            WP_CAL_HISTORY_INSERT => {
                "INSERT INTO calendar_history(id,company_id,source,record_id,action,actor_id,version,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING"
            }
            WP_REMINDER_DELIVERY_UPSERT => {
                "INSERT INTO calendar_reminder_deliveries(company_id,appointment_id,occurrence_key,user_id,due_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(appointment_id,occurrence_key,user_id) DO UPDATE SET due_at=excluded.due_at,delivered_at=CASE WHEN calendar_reminder_deliveries.due_at=excluded.due_at THEN calendar_reminder_deliveries.delivered_at ELSE NULL END"
            }
            WP_REMINDER_DELIVERY_CLAIM => {
                "UPDATE calendar_reminder_deliveries SET delivered_at=$1 WHERE appointment_id=$2 AND occurrence_key=$3 AND user_id=$4 AND due_at=$5 AND delivered_at IS NULL RETURNING user_id"
            }
            WP_REMINDER_AUTHORIZATION_INSERT => {
                "INSERT INTO calendar_reminder_execution_authorizations(command_id,appointment_id,recipient_id,company_id,actor_id,assignment_id,action,authority_json,source_hash,source_version,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)"
            }
            WP_DAILY_PLAN_WRITE => {
                "INSERT INTO staff_daily_plans(company_id,user_id,plan_date,items_json,version,last_command_id,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,user_id,plan_date) DO UPDATE SET items_json=excluded.items_json,version=excluded.version,last_command_id=excluded.last_command_id,updated_at=excluded.updated_at WHERE staff_daily_plans.version=$8"
            }
            WP_DAILY_PLAN_READ => {
                "SELECT items_json,version FROM staff_daily_plans WHERE company_id=$1 AND user_id=$2 AND plan_date=$3"
            }
            WP_CAL_REMINDER_RECEIPT_READ => {
                "SELECT 1 FROM command_receipts r WHERE r.command_id=$1 AND r.actor_id=$2 AND r.operation=$3 AND r.authority_json::jsonb->>'companyId'=$4 AND (r.result_json::jsonb->>'id'=$5 OR r.record_id=$6 OR $7='calendar-'||r.command_id AND r.operation='calendar.appointment.reschedule') AND (r.result_json::jsonb->>'version')::bigint>=$8"
            }
            WP_CAL_REMINDER_HISTORY_READ => {
                "SELECT count(DISTINCT h.version) versions FROM calendar_history h JOIN command_receipts r ON r.record_id=h.record_id AND r.actor_id=h.actor_id AND r.authority_json::jsonb->>'companyId'=h.company_id AND (r.result_json::jsonb->>'version')::bigint=h.version AND r.operation='calendar.'||CASE WHEN h.action LIKE 'appointment.status.%' THEN 'appointment.status' ELSE h.action END WHERE h.company_id=$1 AND h.source='appointment' AND h.record_id=$2 AND h.version>$3 AND h.version<=$4"
            }
            WP_PAGE_LAYOUT_SAVE => {
                "INSERT INTO page_layouts(company_id,owner_id,workspace_base,page_key,layout_json,version,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,owner_id,workspace_base,page_key) DO UPDATE SET layout_json=excluded.layout_json,version=excluded.version,updated_at=excluded.updated_at"
            }
            WP_PAGE_LAYOUT_RECEIPT_SAVE => {
                "INSERT INTO page_layout_receipts(id,request_hash,result_json,actor_id,company_id,workspace_base,page_key,action,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"
            }
            WP_QUICK_ACCESS_SAVE => {
                "INSERT INTO quick_access_preferences(user_id,surface,context_key,pinned_ids_json,version,updated_at) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(user_id,surface,context_key) DO UPDATE SET pinned_ids_json=excluded.pinned_ids_json,version=excluded.version,updated_at=excluded.updated_at"
            }
            WP_QUICK_ACCESS_RECEIPT_SAVE => {
                "INSERT INTO quick_access_preference_receipts(id,user_id,surface,context_key,request_hash,result_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)"
            }
            WP_PROJECTION_RECEIPT => {
                "INSERT INTO projection_receipts(event_id,aggregate_id,aggregate_version,applied_at) VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING"
            }
            WP_WORK_ITEM_UPSERT => {
                "INSERT INTO work_items(id,source_type,source_id,source_version,title,subtitle,queue,company_id,branch_id,department_id,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT(source_type,source_id) DO UPDATE SET source_version=excluded.source_version,subtitle=excluded.subtitle,queue=excluded.queue,company_id=excluded.company_id,branch_id=excluded.branch_id,department_id=excluded.department_id,updated_at=excluded.updated_at WHERE work_items.source_version<excluded.source_version"
            }
            WP_PROJECTION_CHECKPOINT => {
                "INSERT INTO projection_checkpoints(projector,last_event_id,last_event_at,updated_at) VALUES('work-items',$1,$2,$3) ON CONFLICT(projector) DO UPDATE SET last_event_id=excluded.last_event_id,last_event_at=excluded.last_event_at,updated_at=excluded.updated_at WHERE projection_checkpoints.last_event_at IS NULL OR projection_checkpoints.last_event_at<=excluded.last_event_at"
            }
            WP_INBOX_STAFF_NOTIFICATION_READ => STAFF_NOTIFICATION_READ_SQL,
            WP_INBOX_DELIVERY_NATIVE_OWNED => INBOX_DELIVERY_NATIVE_OWNED_SQL,
            _ => {
                return Err(BusinessError::invalid(
                    "WORK_OWNER_WRITE_INVALID",
                    "Unsupported owner write kind.",
                ));
            }
        })
    }
}

fn bind_one<'q>(query: BoundQuery<'q>, value: &'q Value) -> BoundQuery<'q> {
    match value {
        Value::Null => query.bind(Option::<String>::None),
        Value::Bool(value) => query.bind(*value),
        Value::Number(number) if number.is_i64() => query.bind(number.as_i64().unwrap_or(0)),
        Value::Number(number) if number.is_u64() => query.bind(number.as_u64().unwrap_or(0) as i64),
        Value::Number(number) => query.bind(number.as_f64().unwrap_or(0.0)),
        Value::String(value) => query.bind(value.clone()),
        other => query.bind(other.to_string()),
    }
}

fn bind_all<'q>(mut query: BoundQuery<'q>, values: &'q [Value]) -> BoundQuery<'q> {
    for value in values {
        query = bind_one(query, value);
    }
    query
}

fn lock_plan(kind: &str) -> bool {
    kind.starts_with("wp_lock_")
}

fn lock_result(affected: u64) -> Value {
    json!({"affected": affected})
}

fn executed_read_sql(plan_sql: &str) -> String {
    format!(
        "SELECT to_jsonb(_r) AS j FROM ({}) _r",
        super::account_switcher_launcher::positional_sql(plan_sql)
    )
}

fn executed_lock_sql(plan_sql: &str) -> String {
    super::account_switcher_launcher::positional_sql(plan_sql)
}

/// Command-level receipt/audit/outbox for a native calendar command. The owner
/// adapter writes the same `command_receipts` shape the retired TypeScript
/// `executeCommand` produced, keyed by the caller's Idempotency-Key. The fixed
/// values carry the caller's replay identity; no caller SQL is admitted.
async fn command_receipt(
    connection: &mut PgConnection,
    command: &OwnerWriteCommand<'_>,
    key: &str,
) -> Result<Value, OwnerWriteError> {
    let missing = || {
        OwnerWriteError::from(BusinessError::invalid(
            "WORK_COMMAND_RECEIPT_INVALID",
            "Provide the complete native command receipt envelope.",
        ))
    };
    let text = |index: usize| -> Result<&str, OwnerWriteError> {
        command
            .values
            .get(index)
            .and_then(Value::as_str)
            .ok_or_else(missing)
    };
    let actor = text(0)?;
    let operation = text(1)?;
    let record_id = text(2)?;
    let request_hash = text(3)?;
    let result_json = text(4)?;
    let authority_json = text(5)?;
    let version = command
        .values
        .get(6)
        .and_then(Value::as_i64)
        .ok_or_else(missing)?;
    let assignment_id = text(7)?;
    if request_hash.chars().count() != 64 || !request_hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(missing());
    }
    if serde_json::from_str::<Value>(authority_json).is_err()
        || serde_json::from_str::<Value>(result_json).is_err()
    {
        return Err(missing());
    }
    let record_type = operation.split('.').take(2).collect::<Vec<_>>().join("_");
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash",
    )
    .bind(key)
    .bind(operation)
    .bind(actor)
    .bind(request_hash)
    .bind(record_id)
    .bind(result_json)
    .bind(command.now)
    .bind(authority_json)
    .fetch_one(&mut *connection)
    .await?;
    if stored != request_hash {
        return Err(OwnerWriteError::from(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )));
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,(SELECT authority_json FROM command_receipts WHERE command_id=$2)) \
         ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("wp-cal-audit-{key}"))
    .bind(key)
    .bind(actor)
    .bind(assignment_id)
    .bind(operation)
    .bind(&record_type)
    .bind(record_id)
    .bind(version)
    .bind(command.now)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("wp-cal-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(&record_type)
    .bind(record_id)
    .bind(version)
    .bind(result_json)
    .bind(command.now)
    .execute(&mut *connection)
    .await?;
    Ok(serde_json::from_str(result_json).unwrap_or(Value::Null))
}

/// Receipt/audit/outbox ledger rows shared by every owner write kind.
async fn ledger_rows(
    connection: &mut PgConnection,
    command: &OwnerWriteCommand<'_>,
    key: &str,
) -> Result<(), OwnerWriteError> {
    let receipt_id = format!("work-owner-write:{}:{}", command.kind, key);
    let audit_id = format!("work-owner-write-audit:{}:{}", command.kind, key);
    let outbox_id = format!("work-owner-write-outbox:{}:{}", command.kind, key);
    let ledger = json!({"kind": command.kind, "companyId": command.company_id});
    sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(&receipt_id)
    .bind(command.kind)
    .bind(command.actor_id)
    .bind(key)
    .bind(command.company_id)
    .bind(&ledger)
    .bind(command.now)
    .bind(json!({}))
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT(id) DO NOTHING",
    )
    .bind(&audit_id)
    .bind(&receipt_id)
    .bind(command.actor_id)
    .bind("")
    .bind(command.kind)
    .bind("owner_write")
    .bind(command.company_id)
    .bind(1_i64)
    .bind("Work native owner write")
    .bind(command.now)
    .bind(json!({}))
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(&outbox_id)
    .bind(&receipt_id)
    .bind(format!("{}.written", command.kind))
    .bind("owner_write")
    .bind(command.company_id)
    .bind(1_i64)
    .bind(ledger.to_string())
    .bind(command.now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

struct InboxPublish {
    event_id: String,
    company_id: String,
    event_key: String,
    source_type: String,
    source_id: String,
    source_version: i64,
    actor_user_id: Option<String>,
    category: String,
    preview: String,
    now: i64,
    recipients: Vec<String>,
    delivery_ids: Vec<String>,
}

fn inbox_publish_invalid() -> OwnerWriteError {
    BusinessError::invalid(
        "WORK_OWNER_WRITE_INVALID",
        "Provide the complete native inbox publish envelope.",
    )
    .into()
}

fn publish_text(values: &[Value], index: usize) -> Result<String, OwnerWriteError> {
    values
        .get(index)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(inbox_publish_invalid)
}

/// Positional inbox publish envelope: event fields, then the recipient
/// and delivery-id JSON arrays (aligned, already de-duplicated by the
/// caller exactly as the retained application de-duplicated them).
fn parse_inbox_publish(values: &[Value]) -> Result<InboxPublish, OwnerWriteError> {
    let event_id = publish_text(values, 0)?;
    let company_id = publish_text(values, 1)?;
    let event_key = publish_text(values, 2)?;
    if event_id.is_empty() || company_id.is_empty() || event_key.is_empty() {
        return Err(inbox_publish_invalid());
    }
    let actor_user_id = match values.get(6) {
        Some(Value::Null) | None => None,
        Some(Value::String(value)) => Some(value.clone()),
        _ => return Err(inbox_publish_invalid()),
    };
    let recipients: Vec<String> = serde_json::from_str(&publish_text(values, 10)?)
        .map_err(|_| inbox_publish_invalid())?;
    let delivery_ids: Vec<String> = serde_json::from_str(&publish_text(values, 11)?)
        .map_err(|_| inbox_publish_invalid())?;
    if recipients.len() != delivery_ids.len() {
        return Err(inbox_publish_invalid());
    }
    Ok(InboxPublish {
        event_id,
        company_id,
        event_key,
        source_type: publish_text(values, 3)?,
        source_id: publish_text(values, 4)?,
        source_version: values
            .get(5)
            .and_then(Value::as_i64)
            .ok_or_else(inbox_publish_invalid)?,
        actor_user_id,
        category: publish_text(values, 7)?,
        preview: publish_text(values, 8)?,
        now: values
            .get(9)
            .and_then(Value::as_i64)
            .ok_or_else(inbox_publish_invalid)?,
        recipients,
        delivery_ids,
    })
}

/// Generic inbox publish mirroring the retained `publishInboxEvent`
/// sequencing: insert the event by key, read back its id, then deliver
/// once per recipient. Every statement is idempotent, so a repeated
/// publish with the same key keeps the first event and deliveries.
async fn inbox_publish(
    connection: &mut PgConnection,
    command: &OwnerWriteCommand<'_>,
) -> Result<Value, OwnerWriteError> {
    let parsed = parse_inbox_publish(command.values)?;
    sqlx::query(INBOX_EVENT_INSERT_SQL)
        .bind(&parsed.event_id)
        .bind(&parsed.company_id)
        .bind(&parsed.event_key)
        .bind(&parsed.source_type)
        .bind(&parsed.source_id)
        .bind(parsed.source_version)
        .bind(parsed.actor_user_id.as_deref())
        .bind(&parsed.category)
        .bind(&parsed.preview)
        .bind(parsed.now)
        .execute(&mut *connection)
        .await?;
    let event_id: Option<String> = sqlx::query_scalar(INBOX_EVENT_BY_KEY_SQL)
        .bind(&parsed.company_id)
        .bind(&parsed.event_key)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(event_id) = event_id else {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "INBOX_EVENT_MISSING",
            "The inbox event is unavailable.",
        )
        .into());
    };
    for (delivery_id, user_id) in parsed.delivery_ids.iter().zip(parsed.recipients.iter()) {
        sqlx::query(INBOX_DELIVERY_INSERT_SQL)
            .bind(delivery_id)
            .bind(&event_id)
            .bind(&parsed.company_id)
            .bind(user_id)
            .bind(parsed.now)
            .execute(&mut *connection)
            .await?;
    }
    Ok(json!({"id": event_id}))
}

impl OwnerWritePort for PgOwnerWrite<'_> {
    type Error = OwnerWriteError;

    async fn execute(
        &mut self,
        command: &OwnerWriteCommand<'_>,
        key: &str,
    ) -> Result<Value, Self::Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("WORK_OWNER_WRITE_TRANSACTION_REQUIRED").into());
        }
        if command.kind == WP_CAL_COMMAND_RECEIPT {
            return command_receipt(&mut *self.connection, command, key).await;
        }
        if command.kind == WP_INBOX_PUBLISH {
            let result = inbox_publish(&mut *self.connection, command).await?;
            ledger_rows(&mut *self.connection, command, key).await?;
            return Ok(result);
        }
        if let Some(plan) = crate::domain::native_read_registry::plan(command.kind, command.values)
        {
            if lock_plan(command.kind) {
                let sql = executed_lock_sql(&plan.sql);
                let outcome =
                    bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), &plan.values)
                        .execute(&mut *self.connection)
                        .await?;
                return Ok(lock_result(outcome.rows_affected()));
            }
            let sql = executed_read_sql(&plan.sql);
            let rows = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), &plan.values)
                .fetch_all(&mut *self.connection)
                .await?;
            let rows: Vec<Value> = rows
                .iter()
                .map(|row| row.try_get::<Value, _>("j").unwrap_or(Value::Null))
                .collect();
            return Ok(json!({"rows": rows}));
        }
        let sql = Self::sql(command.kind).map_err(OwnerWriteError::from)?;
        let result = if reading(command.kind) {
            let rows = bind_all(sqlx::query(sql), command.values)
                .fetch_all(&mut *self.connection)
                .await?;
            match command.kind {
                WP_DAILY_PLAN_READ => rows
                    .first()
                    .map(|row| {
                        json!({
                            "items_json": row.try_get::<Option<String>, _>("items_json").ok().flatten(),
                            "version": row.try_get::<i64, _>("version").unwrap_or(0),
                        })
                    })
                    .unwrap_or(Value::Null),
                WP_CAL_REMINDER_HISTORY_READ => rows
                    .first()
                    .map(|row| {
                        json!({
                            "versions": row.try_get::<i64, _>("versions").unwrap_or(0),
                        })
                    })
                    .unwrap_or(Value::Null),
                WP_INBOX_DELIVERY_NATIVE_OWNED => rows
                    .first()
                    .map(|row| {
                        json!({"native_owned": row.try_get::<i32, _>("native_owned").unwrap_or(0)})
                    })
                    .unwrap_or_else(|| json!({"native_owned": 0})),
                _ => {
                    if rows.is_empty() {
                        Value::Null
                    } else {
                        json!({"found": true})
                    }
                }
            }
        } else if returning(command.kind) {
            let row = bind_all(sqlx::query(sql), command.values)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                json!({"user_id": row.try_get::<Option<String>, _>("user_id").ok().flatten()})
            })
            .unwrap_or(Value::Null)
        } else {
            // Replay before upsert: a repeated Idempotency-Key already has its
            // receipt, so it must no-op rather than re-run the version guard
            // against the advanced version and report a false conflict.
            if command.kind == WP_DAILY_PLAN_WRITE {
                let receipt_id = format!("work-owner-write:{}:{}", command.kind, key);
                let replay = sqlx::query("SELECT 1 FROM command_receipts WHERE command_id=$1")
                    .bind(&receipt_id)
                    .fetch_optional(&mut *self.connection)
                    .await?;
                if replay.is_some() {
                    return Ok(Value::Null);
                }
            }
            let outcome = bind_all(sqlx::query(sql), command.values)
                .execute(&mut *self.connection)
                .await?;
            // The version-guarded upsert no-ops on a stale plan; fail before the ledger.
            if command.kind == WP_DAILY_PLAN_WRITE && outcome.rows_affected() == 0 {
                return Err(OwnerWriteError::from(BusinessError::new(
                    FailureKind::Conflict,
                    "DAILY_PLAN_VERSION_CONFLICT",
                    "The daily plan changed. Reload it before saving.",
                )));
            }
            Value::Null
        };

        ledger_rows(&mut *self.connection, command, key).await?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn inbox_sql_literals_are_exact() {
        assert_eq!(
            INBOX_EVENT_INSERT_SQL,
            "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(company_id,event_key) DO NOTHING"
        );
        assert_eq!(
            INBOX_EVENT_BY_KEY_SQL,
            "SELECT id FROM inbox_events WHERE company_id=$1 AND event_key=$2"
        );
        assert_eq!(
            INBOX_DELIVERY_INSERT_SQL,
            "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(event_id,user_id) DO NOTHING"
        );
        assert_eq!(
            INBOX_DELIVERY_NATIVE_OWNED_SQL,
            "SELECT e.source_type,CASE WHEN e.source_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(e.source_type,e.source_id,e.company_id) THEN 1 ELSE 0 END native_owned FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE d.id=$1 AND d.company_id=$2 AND d.user_id=$3"
        );
        assert_eq!(
            STAFF_NOTIFICATION_READ_SQL,
            "UPDATE staff_notifications SET read_at=$1 WHERE id=$2 AND company_id=$3 AND user_id=$4"
        );
        assert_eq!(
            PgOwnerWrite::sql(WP_INBOX_STAFF_NOTIFICATION_READ).unwrap(),
            STAFF_NOTIFICATION_READ_SQL
        );
        assert_eq!(
            PgOwnerWrite::sql(WP_INBOX_DELIVERY_NATIVE_OWNED).unwrap(),
            INBOX_DELIVERY_NATIVE_OWNED_SQL
        );
    }

    #[test]
    fn projection_checkpoint_is_monotonic() {
        assert_eq!(
            PgOwnerWrite::sql(WP_PROJECTION_CHECKPOINT).unwrap(),
            "INSERT INTO projection_checkpoints(projector,last_event_id,last_event_at,updated_at) VALUES('work-items',$1,$2,$3) ON CONFLICT(projector) DO UPDATE SET last_event_id=excluded.last_event_id,last_event_at=excluded.last_event_at,updated_at=excluded.updated_at WHERE projection_checkpoints.last_event_at IS NULL OR projection_checkpoints.last_event_at<=excluded.last_event_at"
        );
    }

    fn publish_values() -> Vec<Value> {
        vec![
            json!("evt-1"),
            json!("co-1"),
            json!("calendar:a:2:invited"),
            json!("calendar_appointment"),
            json!("a"),
            json!(2),
            Value::Null,
            json!("calendar"),
            json!("Meeting invitation: T"),
            json!(100),
            json!("[\"u-1\",\"u-2\"]"),
            json!("[\"d-1\",\"d-2\"]"),
        ]
    }

    #[test]
    fn inbox_publish_envelope_parses() {
        let parsed = parse_inbox_publish(&publish_values()).unwrap();
        assert_eq!(parsed.event_key, "calendar:a:2:invited");
        assert_eq!(parsed.source_version, 2);
        assert_eq!(parsed.actor_user_id, None);
        assert_eq!(parsed.now, 100);
        assert_eq!(parsed.recipients, ["u-1", "u-2"]);
        assert_eq!(parsed.delivery_ids, ["d-1", "d-2"]);
    }

    #[test]
    fn executed_read_sql_wraps_plan_and_numbers_binds() {
        assert_eq!(
            executed_read_sql("SELECT version FROM calendar_appointments WHERE id=? AND company_id=?"),
            "SELECT to_jsonb(_r) AS j FROM (SELECT version FROM calendar_appointments WHERE id=$1 AND company_id=$2) _r"
        );
        assert_eq!(
            executed_read_sql("SELECT table_name,revision FROM work_cache_revisions ORDER BY table_name"),
            "SELECT to_jsonb(_r) AS j FROM (SELECT table_name,revision FROM work_cache_revisions ORDER BY table_name) _r"
        );
    }

    #[test]
    fn executed_lock_sql_numbers_binds_and_keeps_table_locks() {
        assert_eq!(
            executed_lock_sql("SELECT pg_advisory_xact_lock(hashtextextended(?,0))"),
            "SELECT pg_advisory_xact_lock(hashtextextended($1,0))"
        );
        assert_eq!(
            executed_lock_sql("LOCK TABLE calendar_appointments IN SHARE MODE"),
            "LOCK TABLE calendar_appointments IN SHARE MODE"
        );
        let advisory = crate::domain::native_read_registry::plan(
            crate::domain::native_read_registry::WP_LOCK_PAGE_LAYOUT,
            &[json!("page:layout")],
        )
        .expect("advisory lock plan");
        assert_eq!(
            executed_lock_sql(&advisory.sql),
            "SELECT pg_advisory_xact_lock(hashtextextended($1,0))"
        );
        let table = crate::domain::native_read_registry::plan(
            crate::domain::native_read_registry::WP_LOCK_CALENDAR_MANUAL_SOURCES,
            &[],
        )
        .expect("table lock plan");
        assert_eq!(executed_lock_sql(&table.sql), table.sql);
        assert!(table.sql.starts_with("LOCK TABLE calendar_appointments"));
    }

    #[test]
    fn lock_reply_carries_only_the_affected_count() {
        let reply = lock_result(3);
        assert_eq!(reply, json!({"affected": 3}));
        assert!(reply.get("sql").is_none());
        assert!(reply.get("values").is_none());
    }

    #[test]
    fn only_lock_kinds_execute_as_locks() {
        assert!(lock_plan("wp_lock_calendar_manual_sources"));
        assert!(lock_plan("wp_lock_page_layout"));
        assert!(!lock_plan("wp_rd_calendar_appointment_version"));
        assert!(!lock_plan("wp_rd_work_cache_fence"));
        assert!(!lock_plan("wp_rd_list_page_cursor_asc"));
    }

    #[test]
    fn inbox_publish_envelope_rejects_mismatch() {
        let mut values = publish_values();
        values[11] = json!("[\"d-1\"]");
        assert!(parse_inbox_publish(&values).is_err());
        let mut values = publish_values();
        values[10] = json!("not-json");
        assert!(parse_inbox_publish(&values).is_err());
        let values = publish_values();
        assert!(parse_inbox_publish(&values[..11]).is_err());
        let mut values = publish_values();
        values[6] = json!(7);
        assert!(parse_inbox_publish(&values).is_err());
    }
}
