use crate::owner_write::application_owner_write::{OwnerWriteCommand, OwnerWritePort};
use crate::owner_write::owner_write_registry::{
    AG_INVOCATION_EVIDENCE_INSERT, AG_PRIVATE_SESSION_INSERT, AG_PROVIDER_USAGE_INSERT,
    AG_SESSION_CONTROLS_INSERT, AG_WORKFLOW_COMMIT, AG_WORKSPACE_TURN_ENGLISH,
    AG_WORKSPACE_TURN_FAILED, AG_WORKSPACE_TURN_INSERT, AG_WORKSPACE_TURN_READY,
    AG_WORKSPACE_TURN_TRANSLATION_FAILED, AG_WORKSPACE_TURN_TRANSLATION_READY,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use sqlx::Connection;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{Database, PgConnection, Postgres, query::Query};

pub type OwnerWriteError = PgTransactionError<BusinessError>;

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
            AG_PRIVATE_SESSION_INSERT =>
                "INSERT INTO ai_private_sessions(id,company_id,user_id,assignment_id,scope_key,conversation_key,agent_assignment_id,created_at,last_used_at,generation) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(company_id,user_id,assignment_id,scope_key,conversation_key,generation) DO NOTHING",
            AG_SESSION_CONTROLS_INSERT =>
                "INSERT INTO ai_private_session_controls(session_id,expires_at,last_used_at,updated_at) VALUES($1,$2,$3,$4) ON CONFLICT(session_id) DO NOTHING",
            AG_INVOCATION_EVIDENCE_INSERT =>
                "INSERT INTO ai_invocation_evidence(id,session_id,turn_id,company_id,user_id,agent_version_id,question_digest,sources_digest,authority_snapshot_json,provider_snapshot_json,outcome,input_tokens,output_tokens,error,created_at,governance_snapshot_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16) ON CONFLICT(turn_id) DO NOTHING",
            AG_PROVIDER_USAGE_INSERT =>
                "INSERT INTO ai_provider_usage(id,company_id,connection_id,revision,model,feature,status,input_tokens,output_tokens,created_at,branch_id,funding_source) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT(id) DO NOTHING",
            AG_WORKSPACE_TURN_INSERT =>
                "INSERT INTO ai_workspace_turns(id,company_id,user_id,assignment_id,scope_key,conversation_key,question,paths_json,state,created_at,updated_at,private_session_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8,'running',$9,$10,$11)",
            AG_WORKSPACE_TURN_READY =>
                "UPDATE ai_workspace_turns SET state='ready',answer_json=$1,sources_json=$2,updated_at=$3 WHERE id=$4 AND state='running'",
            AG_WORKSPACE_TURN_FAILED =>
                "UPDATE ai_workspace_turns SET state='failed',error=$1,updated_at=$2 WHERE id=$3 AND state='running'",
            AG_WORKSPACE_TURN_ENGLISH =>
                "UPDATE ai_workspace_turns SET english_answer_json=$1 WHERE id=$2 AND company_id=$3 AND user_id=$4",
            AG_WORKSPACE_TURN_TRANSLATION_READY =>
                "UPDATE ai_workspace_turns SET state='ready',answer_json=$1,updated_at=$2 WHERE id=$3",
            AG_WORKSPACE_TURN_TRANSLATION_FAILED =>
                "UPDATE ai_workspace_turns SET state='failed',updated_at=$1 WHERE id=$2",
            _ => return Err(BusinessError::invalid(
                "AGENT_OWNER_WRITE_INVALID", "Unsupported owner write kind.")),
        })
    }
}

fn bind_one<'q>(query: BoundQuery<'q>, value: &'q Value) -> BoundQuery<'q> {
    match value {
        Value::Null => query.bind(Option::<String>::None),
        Value::Bool(value) => query.bind(*value),
        Value::Number(number) if number.is_i64() => query.bind(number.as_i64().unwrap_or(0)),
        Value::Number(number) if number.is_u64() => {
            query.bind(number.as_u64().unwrap_or(0) as i64)
        }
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

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CONFLICT",
        "The record changed, a reference is unavailable, or this value already exists. Refresh and review again.",
    )
}

async fn update_error(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> BusinessError {
    if !matches!(kind, AG_WORKSPACE_TURN_READY | AG_WORKSPACE_TURN_FAILED) {
        return not_found();
    }
    let Some(id) = values.last().and_then(Value::as_str) else {
        return not_found();
    };
    match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM ai_workspace_turns WHERE id=$1)",
    )
    .bind(id)
    .fetch_one(&mut *connection)
    .await
    {
        Ok(true) => conflict(),
        Ok(false) => not_found(),
        Err(_) => BusinessError::new(
            FailureKind::Unavailable,
            "AGENT_OWNER_WRITE_UNAVAILABLE",
            "The Agent owner write is unavailable.",
        ),
    }
}

fn text(values: &[Value], index: usize, max: usize) -> Result<&str, BusinessError> {
    values
        .get(index)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty() && value.chars().count() <= max)
        .ok_or_else(|| BusinessError::invalid("AGENT_OWNER_WRITE_INVALID", "Invalid workflow ledger value."))
}

/// Workflow-compatible receipt/audit/outbox for an already-native owner
/// command. The owner business statements were executed as their own native
/// kinds; this ledger shares the same owner unit and the same Idempotency-Key,
/// so the TypeScript replay guard reads back the exact result fingerprint.
async fn write_workflow_commit(
    connection: &mut PgConnection,
    command: &OwnerWriteCommand<'_>,
    key: &str,
) -> Result<Value, OwnerWriteError> {
    let operation = text(command.values, 0, 180)?;
    let record_id = text(command.values, 1, 200)?;
    let request_hash = text(command.values, 2, 64)?;
    if request_hash.chars().count() != 64 || !request_hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(BusinessError::invalid("AGENT_OWNER_WRITE_INVALID", "Invalid replay fingerprint.").into());
    }
    let result_json = text(command.values, 3, 64 * 1024)?;
    let authority_json = text(command.values, 4, 16 * 1024)?;
    let actor_id = text(command.values, 5, 200)?;
    let assignment_id = text(command.values, 6, 200)?;
    let record_version = serde_json::from_str::<Value>(result_json)
        .ok()
        .and_then(|value| value.get("version")?.as_i64())
        .filter(|version| *version >= 1)
        .unwrap_or(1);
    let record_type = operation.split('.').next().unwrap_or(operation);
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO UPDATE SET operation=excluded.operation,request_hash=excluded.request_hash,result_json=excluded.result_json \
         RETURNING request_hash",
    )
    .bind(key)
    .bind(operation)
    .bind(actor_id)
    .bind(request_hash)
    .bind(record_id)
    .bind(result_json)
    .bind(command.now)
    .bind(authority_json)
    .fetch_one(&mut *connection)
    .await?;
    if stored != request_hash {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("ag-native-audit-{key}"))
    .bind(key)
    .bind(actor_id)
    .bind(assignment_id)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(record_version)
    .bind(operation)
    .bind(command.now)
    .bind(authority_json)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("ag-native-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(record_version)
    .bind(result_json)
    .bind(command.now)
    .execute(&mut *connection)
    .await?;
    Ok(json!({"ok": true, "kind": AG_WORKFLOW_COMMIT, "result": {"operation": operation}}))
}

impl OwnerWritePort for PgOwnerWrite<'_> {
    type Error = OwnerWriteError;

    async fn execute(
        &mut self,
        command: &OwnerWriteCommand<'_>,
        key: &str,
    ) -> Result<Value, Self::Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("AGENT_OWNER_WRITE_TRANSACTION_REQUIRED").into());
        }
        if command.kind == AG_WORKFLOW_COMMIT {
            return write_workflow_commit(&mut *self.connection, command, key).await;
        }
        let sql = Self::sql(command.kind).map_err(OwnerWriteError::from)?;
        let changed = bind_all(sqlx::query(sql), command.values)
            .execute(&mut *self.connection)
            .await?;
        if matches!(
            command.kind,
            AG_WORKSPACE_TURN_READY
                | AG_WORKSPACE_TURN_FAILED
                | AG_WORKSPACE_TURN_ENGLISH
                | AG_WORKSPACE_TURN_TRANSLATION_READY
                | AG_WORKSPACE_TURN_TRANSLATION_FAILED
        ) && changed.rows_affected() != 1
        {
            return Err(
                update_error(&mut *self.connection, command.kind, command.values)
                    .await
                    .into(),
            );
        }

        let receipt_id = format!("agent-owner-write:{}:{}", command.kind, key);
        let audit_id = format!("agent-owner-write-audit:{}:{}", command.kind, key);
        let outbox_id = format!("agent-owner-write-outbox:{}:{}", command.kind, key);
        let result = json!({"kind": command.kind, "companyId": command.company_id});
        let result_text = result.to_string();
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
        )
        .bind(&receipt_id)
        .bind(command.kind)
        .bind(command.actor_id)
        .bind(key)
        .bind(command.company_id)
        .bind(&result_text)
        .bind(command.now)
        .bind("{}")
        .execute(&mut *self.connection)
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
        .bind("Agent native owner write")
        .bind(command.now)
        .bind("{}")
        .execute(&mut *self.connection)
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
        .bind(&result_text)
        .bind(command.now)
        .execute(&mut *self.connection)
        .await?;
        Ok(result)
    }
}
