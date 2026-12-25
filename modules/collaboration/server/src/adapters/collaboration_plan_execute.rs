use crate::adapters::notification_statement::{
    NotificationStatement, NotificationStatementInput, beta_expire_upload_statement,
    collaboration_org_room_statement, collaboration_org_team_statement,
    expense_draft_write_statement, legal_deadline_notice_statement,
    legal_envelope_expire_statement, legal_escalation_notice_statement,
    legal_feature_notice_statement, legal_sla_notice_statement,
    eligible_people_statement, organization_change_notification_statement,
    plan_attachment_access_event_statement,
    plan_customer_portal_action_statement, plan_customer_portal_notification_statement,
    plan_roster_coverage_statement, plan_values_statement, plan_workflow_notification_statement,
    workflow_command_assertion_clear_statement,
};
use crate::adapters::notification_statement_http::{
    StatementBackend, StatementExecuteFuture, StatementFuture, StatementRequest,
};
use crate::adapters::wf1a7::{supported, wf1a7_statement};
use crate::adapters::wf1a7_http::{
    OwnerWriteBackend, OwnerWriteExecuteFuture, OwnerWriteFuture, OwnerWriteRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, AssertSqlSafe, Column, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;

pub const DEDICATED_NOTIFICATION_KINDS: [&str; 16] = [
    "workflow_command_assertion_clear",
    "roster_coverage",
    "customer_portal",
    "attachment_access_event",
    "customer_portal_action",
    "workflow_notification",
    "collaboration_org_team",
    "collaboration_org_room",
    "expense_draft_write",
    "organization_change",
    "legal_feature",
    "legal_sla",
    "legal_escalation",
    "legal_deadline",
    "legal_envelope_expire",
    "beta_expire_upload",
];

pub fn is_dedicated_notification_kind(kind: &str) -> bool {
    DEDICATED_NOTIFICATION_KINDS.contains(&kind)
}

pub const COLLABORATION_READ_KINDS: [&str; 4] = [
    "collaboration_card_history",
    "collaboration_record_relations",
    "collaboration_action_cards",
    "collaboration_eligible_people",
];

pub fn is_collaboration_read_kind(kind: &str) -> bool {
    COLLABORATION_READ_KINDS.contains(&kind)
}

pub fn collaboration_read_statement(
    company: &str,
    input: &NotificationStatementInput,
) -> Result<Option<NotificationStatement>, BusinessError> {
    match input.kind.as_deref() {
        Some("collaboration_record_relations") => {
            crate::adapters::collaboration_work::record_relations_statement(company).map(Some)
        }
        Some("collaboration_eligible_people") => eligible_people_statement(company).map(Some),
        Some("collaboration_action_cards") => {
            crate::adapters::collaboration_work::action_cards_statement(company, None, None)
                .map(Some)
        }
        Some("collaboration_card_history") => {
            crate::adapters::collaboration_work::card_history_statement(
                company,
                None,
                None,
                input.record_id.as_str(),
            )
            .map(Some)
        }
        _ => Ok(None),
    }
}

pub struct PgCollaborationPlanExecutor {
    pool: DatabasePool,
}

impl PgCollaborationPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub fn resolves_owner_write(kind: &str) -> bool {
        supported(kind)
    }
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "COLLABORATION_OWNER_WRITE_INVALID",
        "Review the collaboration write request.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COLLABORATION_PLAN_UNAVAILABLE",
        "The native Collaboration plan execution is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub fn pg_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut bind = 0usize;
    let mut chars = sql.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\'' | '"' => {
                out.push(character);
                while let Some(next) = chars.next() {
                    out.push(next);
                    if next == character {
                        if chars.peek() == Some(&character) {
                            out.push(chars.next().unwrap());
                            continue;
                        }
                        break;
                    }
                }
            }
            '?' => {
                bind += 1;
                out.push('$');
                out.push_str(&bind.to_string());
            }
            _ => out.push(character),
        }
    }
    out
}

pub fn bind_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments
                .add(Option::<String>::None)
                .map_err(|_| invalid())?,
            Value::Bool(flag) => arguments.add(*flag).map_err(|_| invalid())?,
            Value::Number(number) => {
                if let Some(integer) = number.as_i64() {
                    arguments.add(integer).map_err(|_| invalid())?;
                } else if number.is_u64() {
                    return Err(invalid());
                } else {
                    match number.as_f64() {
                        Some(float) if float.is_finite() => {
                            arguments.add(float).map_err(|_| invalid())?;
                        }
                        _ => return Err(invalid()),
                    }
                }
            }
            Value::String(text) => arguments.add(text.clone()).map_err(|_| invalid())?,
            Value::Array(items) => {
                if items.is_empty() {
                    return Err(invalid());
                }
                if items.iter().all(|item| matches!(item, Value::String(_))) {
                    let mut texts = Vec::with_capacity(items.len());
                    for item in items {
                        match item.as_str() {
                            Some(text) => texts.push(text.to_owned()),
                            None => return Err(invalid()),
                        }
                    }
                    arguments.add(texts).map_err(|_| invalid())?;
                } else if items.iter().all(|item| matches!(item, Value::Number(_))) {
                    let mut numbers = Vec::with_capacity(items.len());
                    for item in items {
                        match item.as_i64() {
                            Some(integer) => numbers.push(integer),
                            None => return Err(invalid()),
                        }
                    }
                    arguments.add(numbers).map_err(|_| invalid())?;
                } else {
                    arguments
                        .add(Value::Array(items.clone()).to_string())
                        .map_err(|_| invalid())?;
                }
            }
            Value::Object(_) => arguments
                .add(value.to_string())
                .map_err(|_| invalid())?,
        }
    }
    Ok(arguments)
}

pub fn standalone_statement(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_lowercase();
    head.starts_with("select")
        || head.starts_with("with")
        || head.starts_with("insert")
        || head.starts_with("update")
        || head.starts_with("delete")
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_lowercase();
    head.starts_with("select")
        || head.starts_with("with")
        || head.contains(" returning ")
}

fn cell(row: &sqlx::postgres::PgRow, column: &sqlx::postgres::PgColumn) -> Result<Value, BusinessError> {
    let name = column.name();
    match column.type_info().name() {
        "BOOL" => Ok(row
            .try_get::<Option<bool>, _>(name)
            .map_err(|_| unavailable())?
            .map(Value::from)
            .unwrap_or(Value::Null)),
        "INT2" => Ok(row
            .try_get::<Option<i16>, _>(name)
            .map_err(|_| unavailable())?
            .map(|value| Value::from(i64::from(value)))
            .unwrap_or(Value::Null)),
        "INT4" => Ok(row
            .try_get::<Option<i32>, _>(name)
            .map_err(|_| unavailable())?
            .map(|value| Value::from(i64::from(value)))
            .unwrap_or(Value::Null)),
        "INT8" => Ok(row
            .try_get::<Option<i64>, _>(name)
            .map_err(|_| unavailable())?
            .map(Value::from)
            .unwrap_or(Value::Null)),
        "FLOAT4" => Ok(row
            .try_get::<Option<f32>, _>(name)
            .map_err(|_| unavailable())?
            .map(|value| Value::from(f64::from(value)))
            .unwrap_or(Value::Null)),
        "FLOAT8" => Ok(row
            .try_get::<Option<f64>, _>(name)
            .map_err(|_| unavailable())?
            .and_then(|value| serde_json::Number::from_f64(value).map(Value::Number))
            .unwrap_or(Value::Null)),
        "JSON" | "JSONB" => Ok(row
            .try_get::<Option<Value>, _>(name)
            .map_err(|_| unavailable())?
            .unwrap_or(Value::Null)),
        _ => {
            if let Ok(Some(text)) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::String(text));
            }
            if let Ok(None::<String>) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(integer)) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::from(integer));
            }
            if let Ok(None::<i64>) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(float)) = row.try_get::<Option<f64>, _>(name) {
                return Ok(serde_json::Number::from_f64(float)
                    .map(Value::Number)
                    .unwrap_or(Value::Null));
            }
            if let Ok(None::<f64>) = row.try_get::<Option<f64>, _>(name) {
                return Ok(Value::Null);
            }
            match row.try_get::<Option<Value>, _>(name) {
                Ok(value) => Ok(value.unwrap_or(Value::Null)),
                Err(_) => Err(unavailable()),
            }
        }
    }
}

pub fn row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name().to_owned();
        let value = cell(row, column)?;
        object.insert(name, value);
    }
    Ok(Value::Object(object))
}

pub async fn execute_statement(
    connection: &mut PgConnection,
    statement: &NotificationStatement,
) -> Result<Value, BusinessError> {
    if crate::adapters::wf1a7::placeholder_count(&statement.sql) != statement.values.len() {
        return Err(invalid());
    }
    let arguments = bind_values(&statement.values)?;
    let sql = pg_sql(&statement.sql);
    if returns_rows(&statement.sql) {
        let rows = sqlx::query_with(AssertSqlSafe(sql), arguments)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        if rows.len() > MAX_ROWS {
            return Err(unavailable());
        }
        let rows = rows
            .iter()
            .map(row_to_json)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(serde_json::json!({"rows": rows}))
    } else {
        let result = sqlx::query_with(AssertSqlSafe(sql), arguments)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}

fn executed_value(kind: Option<&str>, statement: &NotificationStatement, outcome: Value) -> Value {
    let mut object = serde_json::Map::new();
    if let Some(kind) = kind {
        object.insert("kind".to_owned(), Value::String(kind.to_owned()));
    }
    object.insert("sql".to_owned(), Value::String(statement.sql.clone()));
    object.insert(
        "values".to_owned(),
        Value::Array(statement.values.clone()),
    );
    if let Value::Object(outcome) = outcome {
        for (key, value) in outcome {
            object.insert(key, value);
        }
    }
    Value::Object(object)
}

fn company_from_headers(headers: &HeaderMap) -> Result<String, BusinessError> {
    let mut values = headers.get_all("x-erpx-context-company").iter();
    let company = values
        .next()
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .ok_or_else(invalid)?
        .to_owned();
    if values.next().is_some() || company.chars().count() > 200 {
        return Err(invalid());
    }
    Ok(company)
}

fn user_from_headers(headers: &HeaderMap) -> Option<String> {
    let mut values = headers.get_all("x-erpx-context-user").iter();
    let user = values.next()?.to_str().ok()?.to_owned();
    if values.next().is_some() || user.is_empty() {
        return None;
    }
    Some(user)
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

#[derive(Clone)]
struct PlanReceipt {
    key: String,
    operation: String,
    actor: String,
    record_id: String,
    hash: String,
    company: String,
    now: i64,
}

async fn replay_plan_receipt(
    connection: &mut PgConnection,
    receipt: &PlanReceipt,
) -> Result<Option<Value>, BusinessError> {
    let row = sqlx::query(
        "SELECT operation,actor_id,request_hash,record_id,result_json,authority_json FROM command_receipts WHERE command_id=$1 FOR SHARE",
    )
    .bind(&receipt.key)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let Some(row) = row else {
        return Ok(None);
    };
    let stored_operation: String = row.try_get(0).map_err(|_| unavailable())?;
    let stored_actor: String = row.try_get(1).map_err(|_| unavailable())?;
    let stored_hash: String = row.try_get(2).map_err(|_| unavailable())?;
    let stored_record: String = row.try_get(3).map_err(|_| unavailable())?;
    let raw: Option<String> = row.try_get(4).map_err(|_| unavailable())?;
    let authority: Option<String> = row.try_get(5).map_err(|_| unavailable())?;
    let stored_company = authority
        .as_deref()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.get("companyId").and_then(Value::as_str).map(str::to_owned));
    if crate::adapters::command_ledger::legacy_receipt(
        &stored_hash,
        stored_company.as_deref(),
    ) {
        sqlx::query("DELETE FROM command_receipts WHERE command_id=$1")
            .bind(&receipt.key)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        return Ok(None);
    }
    if stored_operation != receipt.operation
        || stored_actor != receipt.actor
        || stored_hash != receipt.hash
        || stored_record != receipt.record_id
        || stored_company.as_deref() != Some(receipt.company.as_str())
    {
        return Err(idempotency_conflict());
    }
    let raw = raw.ok_or_else(unavailable)?;
    serde_json::from_str(&raw).map(Some).map_err(|_| unavailable())
}

async fn write_plan_receipt(
    connection: &mut PgConnection,
    receipt: &PlanReceipt,
    result: &Value,
) -> Result<Option<Value>, BusinessError> {
    let raw = serde_json::to_string(result).map_err(|_| unavailable())?;
    let authority = serde_json::json!({"companyId": receipt.company}).to_string();
    let written = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6::text,$7,$8::text) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(&receipt.key)
    .bind(&receipt.operation)
    .bind(&receipt.actor)
    .bind(&receipt.hash)
    .bind(&receipt.record_id)
    .bind(&raw)
    .bind(receipt.now)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    if written.rows_affected() > 0 {
        return Ok(None);
    }
    match replay_plan_receipt(connection, receipt).await? {
        Some(stored) => Ok(Some(stored)),
        None => Err(idempotency_conflict()),
    }
}

async fn build_owner_write(
    connection: &mut PgConnection,
    command: &crate::adapters::wf1a7_http::OwnerWriteCommand,
    key: &str,
    company_id: &str,
) -> Result<NotificationStatement, BusinessError> {
    let company = CompanyId::new(company_id).map_err(|_| invalid())?;
    let input = NotificationStatementInput {
        company_id: company_id.to_owned(),
        user_id: String::new(),
        record_type: String::new(),
        record_id: String::new(),
        record_version: 1,
        message: String::new(),
        now: if command.now > 0 { command.now } else { 1 },
        idempotency_key: key.to_owned(),
        kind: Some(command.kind.clone()),
        lead_id: None,
        identifier: None,
        approver_user_id: None,
        item_id: None,
        bill_id: None,
        rfq_id: None,
        audience: None,
        event: None,
        order_id: None,
        change: None,
        timestamp: None,
        post_id: None,
        source_hash: None,
        ai_draft_id: None,
        document_table: None,
        recipient_sql: None,
        node_id: None,
        scope_node_id: None,
        runtime_predicate: None,
        table_name: None,
        cte_prefix: None,
        source_access_sql: None,
        target_kind: None,
        target_id: None,
        values_json: Some(serde_json::to_string(&command.values).map_err(|_| invalid())?),
    };
    wf1a7_statement(
        connection,
        &company,
        &input,
        command.predicate.as_deref(),
        command.target.as_deref(),
    )
    .await
    .map_err(business)
}

async fn build_notification(
    connection: &mut PgConnection,
    input: &NotificationStatementInput,
) -> Result<Option<NotificationStatement>, BusinessError> {
    let company = CompanyId::new(&input.company_id).map_err(|_| invalid())?;
    crate::adapters::notification_statement::ready(connection, &company)
        .await
        .map_err(business)?;
    if let Some(kind) = input.kind.as_deref() {
        match kind {
            "workflow_command_assertion_clear" => {
                return workflow_command_assertion_clear_statement(connection, &company, input)
                    .await
                    .map(Some)
                    .map_err(business);
            }
            "roster_coverage" => {
                return plan_roster_coverage_statement(&company, input).map(Some);
            }
            "customer_portal" => {
                return plan_customer_portal_notification_statement(&company, input).map(Some);
            }
            "attachment_access_event" => {
                return plan_attachment_access_event_statement(&company, input).map(Some);
            }
            "customer_portal_action" => {
                return Ok(Some(plan_customer_portal_action_statement(&company, input)));
            }
            "workflow_notification" => {
                return plan_workflow_notification_statement(&company, input).map(Some);
            }
            "collaboration_org_team" => {
                return collaboration_org_team_statement(connection, &company, input)
                    .await
                    .map(Some)
                    .map_err(business);
            }
            "collaboration_org_room" => {
                return collaboration_org_room_statement(connection, &company, input)
                    .await
                    .map(Some)
                    .map_err(business);
            }
            "expense_draft_write" => {
                return expense_draft_write_statement(connection, &company, input)
                    .await
                    .map(Some)
                    .map_err(business);
            }
            "organization_change" => {
                return organization_change_notification_statement(
                    connection,
                    &company,
                    input.record_id.as_str(),
                    &input.idempotency_key,
                    input.event.as_deref().unwrap_or("submitted"),
                )
                .await
                .map(Some)
                .map_err(business);
            }
            "legal_feature" => {
                return legal_feature_notice_statement(connection, &company, input)
                    .await
                    .map(Some)
                    .map_err(business);
            }
            "legal_sla" => {
                return legal_sla_notice_statement(connection, &company, input)
                    .await
                    .map(Some)
                    .map_err(business);
            }
            "legal_escalation" => {
                return legal_escalation_notice_statement(connection, &company, input)
                    .await
                    .map(Some)
                    .map_err(business);
            }
            "legal_deadline" => {
                return legal_deadline_notice_statement(connection, &company, input)
                    .await
                    .map(Some)
                    .map_err(business);
            }
            "legal_envelope_expire" => {
                return legal_envelope_expire_statement(connection, &company, input)
                    .await
                    .map(Some)
                    .map_err(business);
            }
            "beta_expire_upload" => {
                return beta_expire_upload_statement(connection, &company, input)
                    .await
                    .map(Some)
                    .map_err(business);
            }
            "collaboration_card_history" | "collaboration_record_relations"
            | "collaboration_action_cards" | "collaboration_eligible_people" => {
                return collaboration_read_statement(company.as_str(), input);
            }
            _ => {}
        }
        if let Some(planned) = plan_values_statement(kind, input) {
            return planned.map(Some);
        }
    }
    crate::adapters::notification_statement::notification_statement(connection, &company, input)
        .await
        .map(Some)
        .map_err(business)
}

impl OwnerWriteBackend for PgCollaborationPlanExecutor {
    fn statement<'a>(&'a self, request: OwnerWriteRequest<'a>) -> OwnerWriteFuture<'a> {
        Box::pin(async move {
            let company = company_from_headers(request.headers)?;
            let pool = self.pool.clone();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let command = request.command.clone();
                    let key = request.key.to_owned();
                    let company = company.clone();
                    Box::pin(async move {
                        build_owner_write(connection, &command, &key, &company)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn execute_plan<'a>(&'a self, request: OwnerWriteRequest<'a>) -> OwnerWriteExecuteFuture<'a> {
        Box::pin(async move {
            let company = company_from_headers(request.headers)?;
            if !supported(&request.command.kind) {
                return Err(invalid());
            }
            let kind = request.command.kind.clone();
            let receipt = if request.key.is_empty() {
                None
            } else {
                let canonical = serde_json::json!({
                    "kind": request.command.kind,
                    "values": request.command.values,
                    "target": request.command.target,
                    "predicate": request.command.predicate,
                });
                Some(PlanReceipt {
                    key: request.key.to_owned(),
                    operation: request.command.kind.clone(),
                    actor: user_from_headers(request.headers).ok_or_else(invalid)?,
                    record_id: request.key.to_owned(),
                    hash: crate::adapters::command_ledger::fingerprint_value(
                        &request.command.kind,
                        &canonical,
                    ),
                    company: company.clone(),
                    now: if request.command.now > 0 {
                        request.command.now
                    } else {
                        1
                    },
                })
            };
            let pool = self.pool.clone();
            let value = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let command = request.command.clone();
                    let key = request.key.to_owned();
                    let company = company.clone();
                    let kind = kind.clone();
                    let receipt = receipt.clone();
                    Box::pin(async move {
                        CompanyId::new(&company).map_err(|_| invalid())?;
                        if let Some(receipt) = &receipt {
                            if let Some(stored) =
                                replay_plan_receipt(connection, receipt).await?
                            {
                                return Ok(stored);
                            }
                        }
                        let statement = build_owner_write(connection, &command, &key, &company)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let outcome = execute_statement(connection, &statement)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let value = executed_value(Some(&kind), &statement, outcome);
                        if let Some(receipt) = &receipt {
                            if let Some(stored) =
                                write_plan_receipt(connection, receipt, &value).await?
                            {
                                return Ok(stored);
                            }
                        }
                        Ok(value)
                    })
                })
                .await
                .map_err(business)?;
            Ok(Some(value))
        })
    }
}

impl StatementBackend for PgCollaborationPlanExecutor {
    fn statement<'a>(&'a self, request: StatementRequest<'a>) -> StatementFuture<'a> {
        Box::pin(async move {
            let company = company_from_headers(request.headers)?;
            let mut input = request.input;
            if !input.company_id.is_empty() && input.company_id != company {
                return Err(invalid());
            }
            input.company_id = company;
            let pool = self.pool.clone();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let input = input.clone();
                    Box::pin(async move {
                        build_notification(connection, &input)
                            .await
                            .map_err(PgTransactionError::Business)?
                            .ok_or_else(|| PgTransactionError::Business(unavailable()))
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn execute_plan<'a>(&'a self, request: StatementRequest<'a>) -> StatementExecuteFuture<'a> {
        Box::pin(async move {
            let company = company_from_headers(request.headers)?;
            let mut input = request.input;
            if !input.company_id.is_empty() && input.company_id != company {
                return Err(invalid());
            }
            input.company_id = company.clone();
            let kind = input.kind.clone();
            let receipt = if input.idempotency_key.is_empty() {
                None
            } else {
                let operation = kind
                    .clone()
                    .unwrap_or_else(|| "notification_statement".to_owned());
                let record_id = if input.record_id.is_empty() {
                    input.idempotency_key.clone()
                } else {
                    input.record_id.clone()
                };
                let values: Value = input
                    .values_json
                    .as_deref()
                    .and_then(|raw| serde_json::from_str(raw).ok())
                    .unwrap_or(Value::Null);
                let canonical = serde_json::json!({
                    "kind": input.kind.clone(),
                    "operation": operation.clone(),
                    "recordId": record_id.clone(),
                    "values": values,
                    "targetKind": input.target_kind.clone(),
                    "targetId": input.target_id.clone(),
                });
                Some(PlanReceipt {
                    key: input.idempotency_key.clone(),
                    actor: user_from_headers(request.headers).ok_or_else(invalid)?,
                    record_id,
                    hash: crate::adapters::command_ledger::fingerprint_value(
                        &operation,
                        &canonical,
                    ),
                    operation,
                    company: company.clone(),
                    now: input.now,
                })
            };
            let pool = self.pool.clone();
            let value = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let input = input.clone();
                    let kind = kind.clone();
                    let receipt = receipt.clone();
                    Box::pin(async move {
                        let company_id =
                            CompanyId::new(&input.company_id).map_err(|_| invalid())?;
                        crate::adapters::notification_statement::ready(
                            connection,
                            &company_id,
                        )
                        .await
                        .map_err(business)?;
                        if let Some(receipt) = &receipt {
                            if let Some(stored) =
                                replay_plan_receipt(connection, receipt).await?
                            {
                                return Ok(Some(stored));
                            }
                        }
                        let statement = match build_notification(connection, &input)
                            .await
                            .map_err(PgTransactionError::Business)?
                        {
                            Some(statement) => statement,
                            None => return Ok(None),
                        };
                        if !standalone_statement(&statement.sql) {
                            return Ok(None);
                        }
                        let outcome = execute_statement(connection, &statement)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let value =
                            executed_value(kind.as_deref(), &statement, outcome);
                        if let Some(receipt) = &receipt {
                            if let Some(stored) =
                                write_plan_receipt(connection, receipt, &value).await?
                            {
                                return Ok(Some(stored));
                            }
                        }
                        Ok(Some(value))
                    })
                })
                .await
                .map_err(business)?;
            Ok(value)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::wf1a7::{SOCIAL_POST_VERSION_STEP, system_supported};
    use serde_json::json;

    #[test]
    fn only_owner_write_kinds_resolve_for_execution() {
        assert!(PgCollaborationPlanExecutor::resolves_owner_write(
            SOCIAL_POST_VERSION_STEP
        ));
        assert!(!PgCollaborationPlanExecutor::resolves_owner_write(
            "not_a_real_kind"
        ));
        assert!(!PgCollaborationPlanExecutor::resolves_owner_write(""));
        assert!(system_supported(SOCIAL_POST_VERSION_STEP));
    }

    #[test]
    fn dedicated_notification_kinds_resolve_for_execution() {
        assert_eq!(DEDICATED_NOTIFICATION_KINDS.len(), 16);
        for kind in DEDICATED_NOTIFICATION_KINDS {
            assert!(is_dedicated_notification_kind(kind), "{kind}");
            assert!(PgCollaborationPlanExecutor::resolves_owner_write(
                SOCIAL_POST_VERSION_STEP
            ));
        }
        assert!(!is_dedicated_notification_kind("bogus"));
        assert!(!is_dedicated_notification_kind(""));
        assert!(!is_dedicated_notification_kind("customer_portal_action_extra"));
    }

    #[test]
    fn collaboration_read_kinds_plan_pure_company_reads() {
        assert_eq!(COLLABORATION_READ_KINDS.len(), 4);
        for kind in COLLABORATION_READ_KINDS {
            assert!(is_collaboration_read_kind(kind), "{kind}");
            assert!(!is_dedicated_notification_kind(kind), "{kind}");
        }
        assert!(!is_collaboration_read_kind("organization_change"));
        let input = |kind: &str| NotificationStatementInput {
            kind: Some(kind.to_owned()),
            record_id: "card-1".to_owned(),
            ..Default::default()
        };
        let same = |a: NotificationStatement, b: NotificationStatement| {
            assert_eq!(a.sql, b.sql);
            assert_eq!(a.values, b.values);
        };
        let relations = collaboration_read_statement("company", &input("collaboration_record_relations"))
            .unwrap()
            .unwrap();
        assert!(relations.sql.starts_with("SELECT"));
        same(
            relations,
            crate::adapters::collaboration_work::record_relations_statement("company").unwrap(),
        );
        same(
            collaboration_read_statement("company", &input("collaboration_eligible_people"))
                .unwrap()
                .unwrap(),
            eligible_people_statement("company").unwrap(),
        );
        same(
            collaboration_read_statement("company", &input("collaboration_action_cards"))
                .unwrap()
                .unwrap(),
            crate::adapters::collaboration_work::action_cards_statement("company", None, None)
                .unwrap(),
        );
        same(
            collaboration_read_statement("company", &input("collaboration_card_history"))
                .unwrap()
                .unwrap(),
            crate::adapters::collaboration_work::card_history_statement(
                "company",
                None,
                None,
                "card-1",
            )
            .unwrap(),
        );
        assert!(collaboration_read_statement("company", &input("bogus"))
            .unwrap()
            .is_none());
        assert!(collaboration_read_statement("", &input("collaboration_record_relations")).is_err());
    }

    #[test]
    fn plan_receipt_write_binds_json_text_columns_as_text() {
        let source = include_str!("collaboration_plan_execute.rs");
        let cast = ["VALUES($1,$2,$3,$4,$5,$6", "::text,$7,$8::text)"].concat();
        let plain = ["VALUES($1,$2,$3,$4,$5,$6", ",$7,$8)"].concat();
        assert!(source.contains(&cast));
        assert!(!source.contains(&plain));
    }

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("UPDATE t SET x=?"), "UPDATE t SET x=$1");
    }

    #[test]
    fn bind_values_accept_scalars_and_owner_arrays() {
        assert!(bind_values(&[
            Value::Null,
            Value::Bool(true),
            json!(42),
            json!(-7),
            json!(1.5),
            json!("company-1"),
            json!(["a", "b"]),
            json!([1, 2]),
            json!({}),
        ])
        .is_ok());
        assert!(bind_values(&[json!([])])
            .is_err());
        assert!(bind_values(&[json!([1, 1.5])]).is_err());
        assert!(bind_values(&[Value::Number(
            serde_json::Number::from(u64::MAX)
        )])
        .is_err());
    }

    #[test]
    fn standalone_classification_rejects_bare_guard_conditions() {
        assert!(!standalone_statement(
            "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND version=? AND published_post_id IS NULL)"
        ));
        assert!(!standalone_statement("NOT EXISTS(SELECT 1 FROM t)"));
        assert!(!standalone_statement("(SELECT count(*) FROM t WHERE id=?) = 1"));
        assert!(!standalone_statement("NOT iam_same_person(?, ?, ?)"));
        assert!(standalone_statement("SELECT 1 FROM t WHERE id=?"));
        assert!(standalone_statement("  select id from t"));
        assert!(standalone_statement("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(standalone_statement("INSERT INTO t VALUES(1)"));
        assert!(standalone_statement("UPDATE t SET x=1"));
        assert!(standalone_statement("DELETE FROM t WHERE id=1"));
    }

    #[test]
    fn row_returning_classification_covers_writes_with_returning() {
        assert!(returns_rows("SELECT 1"));
        assert!(returns_rows("  select id from t"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(returns_rows(
            "UPDATE t SET x=1 RETURNING id"
        ));
        assert!(!returns_rows("UPDATE t SET x=1"));
        assert!(!returns_rows("INSERT INTO t VALUES(1)"));
        assert!(!returns_rows("DELETE FROM t WHERE id=1"));
    }

    #[test]
    fn company_header_bound_is_enforced() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-erpx-context-company",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_str(
                &"a".repeat(200),
            )
            .unwrap(),
        );
        assert!(company_from_headers(&headers).is_ok());
        headers.insert(
            "x-erpx-context-company",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_str(
                &"a".repeat(201),
            )
            .unwrap(),
        );
        assert!(company_from_headers(&headers).is_err());
        assert!(company_from_headers(&HeaderMap::new()).is_err());
    }
}
