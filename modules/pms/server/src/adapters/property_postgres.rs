//! PostgreSQL adapter for the native PMS property configuration commands.
//!
//! Only PMS-owned rows are read or written here: `pms_properties`,
//! `pms_records`, `pms_booking_payments`, `pms_booking_emails` and the
//! shared `command_receipts`, `audit_events` and `outbox_events`
//! records. The caller owns the serializable transaction; this adapter
//! never commits or retries on its own. The repository half touches
//! only PMS-owned rows; [`PgPmsPropertyPorts`] below runs the retained
//! cross-owner probes (organization branch, Finance chart/accounts,
//! party/product scope, attachment publications, POS Stripe
//! connection) inside the same caller unit.
use crate::adapters::native_read_sql::PmsReadMode;
use crate::adapters::room_board::record_row;
use crate::application::property::{
    PmsBookingPublishFacts, PmsPropertyPorts, PmsPropertyReferenceFacts, PmsPropertyRepository,
};
use crate::application::room_board::PmsBoardFuture;
use crate::domain::property::{
    ACCOUNT_KEYS, PmsAccountIds, PmsAccountingBootstrapInput, PmsAccountingSaveInput,
    PmsPropertyActor, PmsPropertyCommand, PmsPropertyFacts, PmsPropertyOperation, PmsPropertyPlan,
    PmsPropertyReadiness, PmsPropertyResult, PmsPropertySetupValidation, created_property_id,
    record_invalid,
};
use crate::domain::room_board::{PmsPropertyRow, not_found};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug)]
struct LoadedCommand {
    operation: PmsPropertyOperation,
    property_id: String,
    expected_version: i64,
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn version_conflict() -> BusinessError {
    conflict(
        "PMS_VERSION_CONFLICT",
        "Hotel data changed. Load the latest version and review again.",
    )
}

fn idempotency_conflict() -> BusinessError {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn unavailable(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_PROPERTY_RECORD_INVALID",
        message,
    )
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("PMS_PROPERTY_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("PMS_PROPERTY_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Take the reviewed PMS pre-snapshot fence before the first owner read.
pub async fn lock_property_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE pms_properties,pms_records,pms_booking_payments,pms_booking_emails \
         IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    )
    .execute(&mut *c)
    .await
    .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(())
}

fn property_row(row: &PgRow) -> Result<PmsPropertyRow, Error> {
    Ok(PmsPropertyRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        name: row.try_get("name")?,
        business_date: row.try_get("business_date")?,
        state: row.try_get("state")?,
        config_json: row.try_get("config_json")?,
        version: row.try_get("version")?,
    })
}

async fn property(
    c: &mut PgConnection,
    actor: &PmsPropertyActor,
    property_id: &str,
) -> Result<PmsPropertyRow, Error> {
    let row = sqlx::query(
        "SELECT id,company_id,branch_id,name,business_date,state,config_json,version \
         FROM pms_properties WHERE id=$1 AND company_id=$2 \
         AND ($3::text IS NULL OR branch_id=$3) FOR UPDATE",
    )
    .bind(property_id)
    .bind(&actor.board.company_id)
    .bind(actor.board.branch_id.as_deref())
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| Error::from(not_found()))?;
    property_row(&row)
}

async fn exists(c: &mut PgConnection, sql: &'static str, property_id: &str) -> Result<bool, Error> {
    sqlx::query_scalar::<_, bool>(sql)
        .bind(property_id)
        .fetch_one(&mut *c)
        .await
        .map_err(Error::from)
}

async fn named_records(
    c: &mut PgConnection,
    property_id: &str,
    kind: &str,
    ids: &[String],
) -> Result<Vec<crate::domain::room_board::PmsRecord>, Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        "SELECT id,kind,version,updated_at,data_json FROM pms_records \
         WHERE property_id=$1 AND kind=$2 AND id=ANY($3)",
    )
    .bind(property_id)
    .bind(kind)
    .bind(ids)
    .fetch_all(&mut *c)
    .await?;
    rows.iter().map(record_row).collect()
}

fn authority_json(actor: &PmsPropertyActor) -> String {
    json!({
        "companyId": actor.board.company_id,
        "branchId": actor.board.branch_id,
        "departmentId": actor.board.department_id,
        "userId": actor.board.user_id,
        "assignmentId": actor.assignment_id,
        "role": actor.role,
        "revision": actor.revision,
        "assignmentVersion": actor.assignment_version,
        "personIds": actor.person_ids,
    })
    .to_string()
}

async fn insert_receipt(
    c: &mut PgConnection,
    actor: &PmsPropertyActor,
    key: &CommandKey,
    request_hash: &str,
    operation: PmsPropertyOperation,
    result: &PmsPropertyResult,
    now: i64,
) -> Result<(), Error> {
    let raw = serde_json::to_string(result)
        .map_err(|_| Error::from(unavailable("The property result could not be retained.")))?;
    let changed = sqlx::query(
        "INSERT INTO command_receipts\
         (command_id,operation,actor_id,request_hash,record_id,result_json,created_at,\
         authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key.as_str())
    .bind(operation.receipt_operation())
    .bind(&actor.board.user_id)
    .bind(request_hash)
    .bind(&result.property_id)
    .bind(raw)
    .bind(now)
    .bind(authority_json(actor))
    .execute(&mut *c)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(Error::from(idempotency_conflict()));
    }
    Ok(())
}

async fn insert_property(
    c: &mut PgConnection,
    plan: &PmsPropertyPlan,
    now: i64,
) -> Result<(), Error> {
    let create = plan.create.as_ref().ok_or_else(|| {
        Error::from(unavailable(
            "The property creation could not be written safely.",
        ))
    })?;
    let existing: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM pms_properties WHERE company_id=$1 AND branch_id=$2)",
    )
    .bind(&create.company_id)
    .bind(&create.branch_id)
    .fetch_one(&mut *c)
    .await?;
    if existing {
        return Err(Error::from(conflict(
            "PMS_CONFLICT",
            "Data or balances changed. Load the latest version",
        )));
    }
    let changed = sqlx::query(
        "INSERT INTO pms_properties\
         (id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(&plan.result.id)
    .bind(&create.company_id)
    .bind(&create.branch_id)
    .bind(&plan.name)
    .bind(&plan.business_date)
    .bind(&plan.state)
    .bind(&plan.config_json)
    .bind(plan.property_version)
    .bind(&create.created_by)
    .bind(now)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(Error::from(conflict(
            "PMS_CONFLICT",
            "Data or balances changed. Load the latest version",
        )));
    }
    Ok(())
}

async fn retry_booking_email(
    c: &mut PgConnection,
    property_id: &str,
    email_id: &str,
    now: i64,
) -> Result<(), Error> {
    let changed = sqlx::query(
        "UPDATE pms_booking_emails \
         SET state='pending',attempts=0,next_attempt_at=$1,lease_until=NULL,last_error=NULL \
         WHERE id=$2 AND property_id=$3 AND state='failed'",
    )
    .bind(now)
    .bind(email_id)
    .bind(property_id)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(Error::from(conflict(
            "PMS_EMAIL_NOT_FAILED",
            "Only failed hotel emails can be retried",
        )));
    }
    Ok(())
}

async fn update_property(
    c: &mut PgConnection,
    actor: &PmsPropertyActor,
    plan: &PmsPropertyPlan,
    expected_version: i64,
    now: i64,
) -> Result<(), Error> {
    if plan.property_version != expected_version + 1 {
        return Err(Error::from(version_conflict()));
    }
    let changed = sqlx::query(
        "UPDATE pms_properties \
         SET name=$1,business_date=$2,state=$3,config_json=$4,version=$5,updated_at=$6 \
         WHERE id=$7 AND company_id=$8 AND version=$9",
    )
    .bind(&plan.name)
    .bind(&plan.business_date)
    .bind(&plan.state)
    .bind(&plan.config_json)
    .bind(plan.property_version)
    .bind(now)
    .bind(&plan.result.property_id)
    .bind(&actor.board.company_id)
    .bind(expected_version)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(Error::from(version_conflict()));
    }
    Ok(())
}

/// Reject a plan whose written row does not match the operation the load
/// read. Adapter guard only, not an authorization decision.
fn shape_ok(loaded: &LoadedCommand, plan: &PmsPropertyPlan) -> bool {
    if loaded.operation.is_create() {
        return plan.create.is_some()
            && plan.retry_email_id.is_none()
            && plan.result.id == loaded.property_id
            && plan.result.property_id == loaded.property_id
            && plan.property_version == 1
            && plan.result.version == 1;
    }
    plan.create.is_none()
        && plan.result.property_id == loaded.property_id
        && plan.result.id == loaded.property_id
        && plan.property_version == loaded.expected_version + 1
        && plan.result.version == loaded.expected_version + 1
        && plan.retry_email_id.is_some()
            == (loaded.operation == PmsPropertyOperation::BookingRetryEmail)
}

async fn insert_audit(
    c: &mut PgConnection,
    actor: &PmsPropertyActor,
    key: &CommandKey,
    operation: PmsPropertyOperation,
    plan: &PmsPropertyPlan,
    now: i64,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO audit_events\
         (id,command_id,actor_id,assignment_id,action,record_type,record_id,\
         record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10)",
    )
    .bind(format!("pms-property-audit-{}", key.as_str()))
    .bind(key.as_str())
    .bind(&actor.board.user_id)
    .bind(&actor.assignment_id)
    .bind(operation.receipt_operation())
    .bind(operation.aggregate())
    .bind(&plan.result.property_id)
    .bind(plan.property_version)
    .bind(now)
    .bind(authority_json(actor))
    .execute(&mut *c)
    .await?;
    Ok(())
}

async fn insert_outbox(
    c: &mut PgConnection,
    actor: &PmsPropertyActor,
    key: &CommandKey,
    operation: PmsPropertyOperation,
    plan: &PmsPropertyPlan,
    now: i64,
) -> Result<(), Error> {
    let authority: Value = serde_json::from_str(&authority_json(actor)).unwrap_or(Value::Null);
    let mut payload = json!({
        "authority": authority,
        "operation": operation.receipt_operation(),
        "id": plan.result.id,
        "propertyId": plan.result.property_id,
        "version": plan.property_version,
    });
    if let Some(email_id) = &plan.retry_email_id {
        payload["emailId"] = json!(email_id);
    }
    sqlx::query(
        "INSERT INTO outbox_events\
         (id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,\
         payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("pms-property-outbox-{}", key.as_str()))
    .bind(key.as_str())
    .bind(operation.receipt_operation())
    .bind(operation.aggregate())
    .bind(&plan.result.property_id)
    .bind(plan.property_version)
    .bind(payload.to_string())
    .bind(now)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// SQL repository bound to the caller's retained serializable unit.
pub struct PgPmsPropertyRepository<'a> {
    connection: &'a mut PgConnection,
    loaded: Option<LoadedCommand>,
}

impl<'a> PgPmsPropertyRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self {
            connection,
            loaded: None,
        }
    }
}

impl PmsPropertyRepository for PgPmsPropertyRepository<'_> {
    type Error = Error;

    fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }

    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsPropertyCommand,
    ) -> PmsBoardFuture<'a, Option<PmsPropertyResult>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let row = sqlx::query(
                "SELECT operation,request_hash,record_id,result_json \
                 FROM command_receipts WHERE command_id=$1 FOR UPDATE",
            )
            .bind(key.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Ok(None);
            };
            let operation: String = row.try_get("operation")?;
            let stored_hash: String = row.try_get("request_hash")?;
            let record_id: String = row.try_get("record_id")?;
            let expected_id = if command.operation().is_create() {
                created_property_id(key)
            } else {
                command.property_id.clone()
            };
            if operation != command.operation().receipt_operation()
                || stored_hash != request_hash
                || record_id != expected_id
            {
                return Err(Error::from(idempotency_conflict()));
            }
            let raw: Option<String> = row.try_get("result_json")?;
            let result = raw
                .and_then(|value| serde_json::from_str::<PmsPropertyResult>(&value).ok())
                .ok_or_else(|| {
                    Error::from(conflict(
                        "IDEMPOTENCY_CONFLICT",
                        "The retained result is unavailable.",
                    ))
                })?;
            Ok(Some(result))
        })
    }

    fn load<'a>(
        &'a mut self,
        actor: &'a PmsPropertyActor,
        command: &'a PmsPropertyCommand,
    ) -> PmsBoardFuture<'a, PmsPropertyFacts, Self::Error> {
        Box::pin(async move {
            lock_property_sources(self.connection).await?;
            self.loaded = None;
            if command.operation().is_create() {
                return Err(Error::from(unavailable(
                    "The property creation has no property to load.",
                )));
            }
            let property = property(self.connection, actor, &command.property_id).await?;
            let operation = command.operation();
            let mut facts = PmsPropertyFacts {
                property: property.clone(),
                has_entries: false,
                booking_payment_pending: false,
                readiness: PmsPropertyReadiness::default(),
                rates: Vec::new(),
                room_types: Vec::new(),
            };
            if matches!(
                operation,
                PmsPropertyOperation::AccountingSave | PmsPropertyOperation::AccountingBootstrap
            ) {
                facts.has_entries = exists(
                    self.connection,
                    "SELECT EXISTS(SELECT 1 FROM pms_records \
                     WHERE property_id=$1 AND kind='entry')",
                    &property.id,
                )
                .await?;
                facts.booking_payment_pending = exists(
                    self.connection,
                    "SELECT EXISTS(SELECT 1 FROM pms_booking_payments \
                     WHERE property_id=$1 AND status='payment_pending')",
                    &property.id,
                )
                .await?;
            }
            if matches!(
                operation,
                PmsPropertyOperation::PropertyEnable | PmsPropertyOperation::BookingSave
            ) {
                facts.readiness = PmsPropertyReadiness {
                    has_room_types: exists(
                        self.connection,
                        "SELECT EXISTS(SELECT 1 FROM pms_records \
                         WHERE property_id=$1 AND kind='room_type')",
                        &property.id,
                    )
                    .await?,
                    has_active_rooms: exists(
                        self.connection,
                        "SELECT EXISTS(SELECT 1 FROM pms_records \
                         WHERE property_id=$1 AND kind='room' \
                         AND data_json::jsonb->>'active'='true')",
                        &property.id,
                    )
                    .await?,
                    has_active_rates: exists(
                        self.connection,
                        "SELECT EXISTS(SELECT 1 FROM pms_records \
                         WHERE property_id=$1 AND kind='rate' \
                         AND data_json::jsonb->>'active'='true')",
                        &property.id,
                    )
                    .await?,
                };
            }
            if operation == PmsPropertyOperation::BookingSave {
                facts.rates = named_records(
                    self.connection,
                    &property.id,
                    "rate",
                    &command.input.booking_rate_ids(),
                )
                .await?;
                facts.room_types = named_records(
                    self.connection,
                    &property.id,
                    "room_type",
                    &command.input.booking_type_ids(),
                )
                .await?;
            }
            self.loaded = Some(LoadedCommand {
                operation,
                property_id: property.id.clone(),
                expected_version: property.version,
            });
            Ok(facts)
        })
    }

    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsPropertyActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsPropertyPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsPropertyResult, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let is_create = plan.create.is_some();
            if is_create {
                lock_property_sources(self.connection).await?;
                if self.loaded.is_some() {
                    return Err(Error::from(unavailable(
                        "The property creation must not load a property.",
                    )));
                }
                let loaded = LoadedCommand {
                    operation: PmsPropertyOperation::PropertyCreate,
                    property_id: plan.result.property_id.clone(),
                    expected_version: 0,
                };
                if !shape_ok(&loaded, &plan) {
                    return Err(Error::from(conflict(
                        "PMS_PROPERTY_RESULT_INVALID",
                        "The property command result is unavailable.",
                    )));
                }
                insert_receipt(
                    self.connection,
                    actor,
                    key,
                    request_hash,
                    loaded.operation,
                    &plan.result,
                    now,
                )
                .await?;
                insert_property(self.connection, &plan, now).await?;
                insert_audit(self.connection, actor, key, loaded.operation, &plan, now).await?;
                insert_outbox(self.connection, actor, key, loaded.operation, &plan, now).await?;
                return Ok(plan.result);
            }
            let loaded = self
                .loaded
                .take()
                .ok_or_else(|| Error::from(PersistenceError::new("PMS_PROPERTY_LOAD_REQUIRED")))?;
            if !shape_ok(&loaded, &plan) {
                return Err(Error::from(conflict(
                    "PMS_PROPERTY_RESULT_INVALID",
                    "The property command result is unavailable.",
                )));
            }
            insert_receipt(
                self.connection,
                actor,
                key,
                request_hash,
                loaded.operation,
                &plan.result,
                now,
            )
            .await?;
            if let Some(email_id) = &plan.retry_email_id {
                retry_booking_email(self.connection, &plan.result.property_id, email_id, now)
                    .await?;
            }
            update_property(self.connection, actor, &plan, loaded.expected_version, now).await?;
            insert_audit(self.connection, actor, key, loaded.operation, &plan, now).await?;
            insert_outbox(self.connection, actor, key, loaded.operation, &plan, now).await?;
            Ok(plan.result)
        })
    }
}

// ---------------------------------------------------------------------------
// Cross-owner ports (`PgPmsPropertyPorts`). Every probe mirrors the
// retained TS statement named in the trait docs, executed on the
// caller's serializable unit over the borrowed connection. Refusals
// fail closed with the retained error codes; nothing here grants
// authority the retained layer would not have granted.
// ---------------------------------------------------------------------------

/// Retained `pmsAccountCategory` mapping.
fn account_category(key: &str) -> &'static str {
    match key {
        "revenue" | "service" => "revenue",
        "advance" | "deposit" | "tax" => "liability",
        "consumption" | "commission" | "cashDifference" => "expense",
        _ => "asset",
    }
}

/// Retained `pmsAccountCode`: `PMS-` plus the key split before each
/// uppercase letter and uppercased (`prepaidTax` -> `PMS-PREPAID-TAX`).
fn account_code(key: &str) -> String {
    let mut code = String::from("PMS-");
    for ch in key.chars() {
        if ch.is_ascii_uppercase() {
            code.push('-');
        }
        code.extend(ch.to_uppercase());
    }
    code
}

/// The bootstrap mapping for one category. Duplicate pairs resolve
/// last-wins (the retained record shape); an empty last value reads
/// as absent, exactly like the retained falsy `selected` check.
fn selected_account<'x>(accounts: &'x [(String, String)], key: &str) -> Option<&'x str> {
    accounts
        .iter()
        .rev()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
        .filter(|value| !value.is_empty())
}

/// Every named bootstrap category is one of the retained account keys.
fn bootstrap_keys_known(accounts: &[(String, String)]) -> bool {
    accounts
        .iter()
        .all(|(key, _)| ACCOUNT_KEYS.contains(&key.as_str()))
}

/// Assemble the fourteen resolved ids in retained declaration order.
fn accounts_from(resolved: &[(&str, String)]) -> PmsAccountIds {
    let get = |key: &str| {
        resolved
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    PmsAccountIds {
        cash: get("cash"),
        bank: get("bank"),
        edc: get("edc"),
        receivable: get("receivable"),
        advance: get("advance"),
        deposit: get("deposit"),
        revenue: get("revenue"),
        service: get("service"),
        tax: get("tax"),
        prepaid_tax: get("prepaidTax"),
        inventory: get("inventory"),
        consumption: get("consumption"),
        commission: get("commission"),
        cash_difference: get("cashDifference"),
    }
}

/// Retained distinctness: one separate account per category.
fn accounts_distinct(accounts: &PmsAccountIds) -> bool {
    let mut values: Vec<&str> = accounts.values().to_vec();
    values.sort();
    values.dedup();
    values.len() == ACCOUNT_KEYS.len()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// Retained 422 refusal (`ports.error(422, code, message)`).
fn bad(code: &'static str, message: &'static str) -> Error {
    Error::from(BusinessError::invalid(code, message))
}

/// Same refusal with the retained per-category message text.
fn bad_key(code: &'static str, message: String) -> Error {
    Error::from(BusinessError::invalid(
        code,
        Box::leak(message.into_boxed_str()) as &'static str,
    ))
}

fn record_bad() -> Error {
    Error::from(record_invalid())
}

/// Retained `ports.environment(name)` truthiness: present and non-empty.
fn env_set(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| !value.is_empty())
}

fn env_is(name: &str, expected: &str) -> bool {
    std::env::var(name).is_ok_and(|value| value == expected)
}

/// Planned-config facts the `booking.save` publish gates consume.
/// `images` carries `(target_type, target_id, publication_id)` in
/// retained order: the property images first, then each room type's.
#[derive(Clone, Debug, Default, PartialEq)]
struct BookingGate {
    published: bool,
    rate_ids: Vec<String>,
    images: Vec<(String, String, String)>,
    fee_approved: bool,
    online_approved: bool,
}

fn approved_by(config: &serde_json::Map<String, Value>, outer: &str) -> Result<bool, Error> {
    match config.get(outer) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Object(nested)) => match nested.get("approvedBy") {
            None | Some(Value::Null) => Ok(false),
            Some(Value::String(value)) => Ok(!value.is_empty()),
            Some(_) => Err(record_bad()),
        },
        Some(_) => Err(record_bad()),
    }
}

fn publication_ids(
    value: Option<&Value>,
    target_type: &str,
    target_id: &str,
    images: &mut Vec<(String, String, String)>,
) -> Result<(), Error> {
    match value {
        None | Some(Value::Null) => Ok(()),
        Some(Value::Array(items)) => {
            for item in items {
                let object = item.as_object().ok_or_else(record_bad)?;
                let publication_id = match object.get("publicationId") {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::String(text)) => text.clone(),
                    Some(_) => return Err(record_bad()),
                };
                images.push((target_type.to_owned(), target_id.to_owned(), publication_id));
            }
            Ok(())
        }
        Some(_) => Err(record_bad()),
    }
}

fn text_list(value: Option<&Value>) -> Result<Vec<String>, Error> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => Ok(text.clone()),
                _ => Err(record_bad()),
            })
            .collect(),
        Some(_) => Err(record_bad()),
    }
}

/// Parse the planned config document into publish-gate facts. A
/// missing `booking` section reads as unpublished (the retained
/// `booking?.published` check); malformed shapes fail closed.
fn booking_gate(config_json: &str) -> Result<BookingGate, Error> {
    let config: Value = serde_json::from_str(config_json).map_err(|_| record_bad())?;
    let config = config.as_object().ok_or_else(record_bad)?;
    let mut gate = BookingGate {
        fee_approved: approved_by(config, "bookingFees")?,
        online_approved: approved_by(config, "onlineAccounting")?,
        ..BookingGate::default()
    };
    let booking = match config.get("booking") {
        None | Some(Value::Null) => return Ok(gate),
        Some(Value::Object(booking)) => booking,
        Some(_) => return Err(record_bad()),
    };
    gate.published = match booking.get("published") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return Err(record_bad()),
    };
    gate.rate_ids = text_list(booking.get("rateIds"))?;
    publication_ids(
        booking.get("images"),
        "pms_property",
        // Target id is filled by the caller from the facts property.
        "",
        &mut gate.images,
    )?;
    match booking.get("roomContent") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rooms)) => {
            for room in rooms {
                let object = room.as_object().ok_or_else(record_bad)?;
                let type_id = match object.get("typeId") {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::String(text)) => text.clone(),
                    Some(_) => return Err(record_bad()),
                };
                publication_ids(
                    object.get("images"),
                    "pms_room_type",
                    &type_id,
                    &mut gate.images,
                )?;
            }
        }
        Some(_) => return Err(record_bad()),
    }
    Ok(gate)
}

/// One rate record's publish-relevant collection facts: a positive
/// cancellation fee percent, and a collection method that is present
/// and not `pay_at_hotel` (retained truthiness; any other present
/// non-`pay_at_hotel` value gates fail-closed).
fn rate_facts(data_json: &str) -> Result<(bool, bool), Error> {
    let data: Value = serde_json::from_str(data_json).map_err(|_| record_bad())?;
    let collection = match data.get("collection") {
        None | Some(Value::Null) => return Ok((false, false)),
        Some(Value::Object(collection)) => collection,
        Some(_) => return Err(record_bad()),
    };
    let fee_positive = match collection.get("cancellationFeePercent") {
        None | Some(Value::Null) => false,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value > 0.0),
        Some(_) => true,
    };
    let method_gated = match collection.get("method") {
        None | Some(Value::Null) => false,
        Some(Value::String(method)) => !method.is_empty() && method != "pay_at_hotel",
        Some(Value::Bool(value)) => *value,
        Some(_) => true,
    };
    Ok((fee_positive, method_gated))
}

/// Production PostgreSQL [`PmsPropertyPorts`]. Stateless: the
/// caller-unit connection arrives per call (from
/// [`PgPmsPropertyRepository::connection`]), so composition builds
/// the repository over `&mut PgConnection` and this unit ports value
/// side by side with no second mutable borrow. A missing connection
/// fails closed before any SQL runs.
pub struct PgPmsPropertyPorts {
    mode: PmsReadMode,
}

impl PgPmsPropertyPorts {
    pub fn new() -> Self {
        Self {
            mode: PmsReadMode::LegacyShared,
        }
    }

    pub fn with_mode(mode: PmsReadMode) -> Self {
        Self { mode }
    }

    pub fn mode(&self) -> PmsReadMode {
        self.mode
    }

    fn require_shared(&self, code: &'static str) -> Result<(), Error> {
        match self.mode {
            PmsReadMode::LegacyShared => Ok(()),
            PmsReadMode::Split => Err(PersistenceError::new(code).into()),
        }
    }
}

impl Default for PgPmsPropertyPorts {
    fn default() -> Self {
        Self::new()
    }
}

impl PmsPropertyPorts for PgPmsPropertyPorts {
    type Error = Error;

    fn branch_exists<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        company_id: &'a str,
        branch_id: &'a str,
    ) -> PmsBoardFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let Some(connection) = connection else {
                return Err(Error::from(PersistenceError::new(
                    "PMS_PROPERTY_CONNECTION_REQUIRED",
                )));
            };
            serializable(&mut *connection).await?;
            // Retained `org_lock_pms_branch_active`.
            let row = sqlx::query(
                "SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 \
                 AND kind='branch' AND status='active' FOR SHARE",
            )
            .bind(branch_id)
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await?;
            Ok(row.is_some())
        })
    }

    fn prepare_bootstrap<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        company_id: &'a str,
        input: &'a PmsAccountingBootstrapInput,
    ) -> PmsBoardFuture<'a, PmsAccountingSaveInput, Self::Error> {
        Box::pin(async move {
            let Some(connection) = connection else {
                return Err(Error::from(PersistenceError::new(
                    "PMS_PROPERTY_CONNECTION_REQUIRED",
                )));
            };
            serializable(&mut *connection).await?;
            self.require_shared("PMS_PROPERTY_FINANCE_OWNER_REQUIRED")?;
            // The retained schema requires the literal Finance
            // acknowledgement; the domain validation refuses earlier
            // in the command flow, this guard fails direct calls closed.
            if !input.finance_reviewed {
                return Err(bad(
                    "PMS_ACCOUNT_INVALID",
                    "Review the Finance acknowledgement before preparing accounting.",
                ));
            }
            // Retained `finance_lock_charts_thb_rows`.
            let chart = sqlx::query(
                "SELECT id FROM finance_charts WHERE id=$1 AND company_id=$2 \
                 AND base_currency='THB' AND status='active' FOR SHARE",
            )
            .bind(&input.chart_id)
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await?;
            if chart.is_none() {
                return Err(bad(
                    "PMS_CHART_INVALID",
                    "Select this company's active THB chart.",
                ));
            }
            if !bootstrap_keys_known(&input.accounts) {
                return Err(bad(
                    "PMS_ACCOUNT_INVALID",
                    "Choose known PMS account categories.",
                ));
            }
            let mut resolved: Vec<(&'static str, String)> = Vec::new();
            for &key in &ACCOUNT_KEYS {
                let category = account_category(key);
                let selected = selected_account(&input.accounts, key);
                // Retained `finance_lock_accounts_id_rows` for a
                // selected mapping, `finance_lock_accounts_code_rows`
                // for the suggested-code reuse probe.
                let existing = if let Some(id) = selected {
                    sqlx::query(
                        "SELECT id,category,currency,status FROM finance_accounts \
                         WHERE id=$1 AND chart_id=$2 AND company_id=$3 FOR SHARE",
                    )
                    .bind(id)
                    .bind(&input.chart_id)
                    .bind(company_id)
                    .fetch_optional(&mut *connection)
                    .await?
                } else {
                    sqlx::query(
                        "SELECT id,category,currency,status FROM finance_accounts \
                         WHERE code=$1 AND chart_id=$2 AND company_id=$3 FOR SHARE",
                    )
                    .bind(account_code(key))
                    .bind(&input.chart_id)
                    .bind(company_id)
                    .fetch_optional(&mut *connection)
                    .await?
                };
                if selected.is_some() || existing.is_some() {
                    let Some(existing) = existing else {
                        return Err(bad_key(
                            "PMS_ACCOUNT_INVALID",
                            format!(
                                "Review the {key} mapping in Finance; its category and currency must match."
                            ),
                        ));
                    };
                    let found_category: String = existing.try_get("category")?;
                    let found_currency: String = existing.try_get("currency")?;
                    let found_status: String = existing.try_get("status")?;
                    if found_category != category
                        || found_currency != "THB"
                        || found_status != "active"
                    {
                        return Err(bad_key(
                            "PMS_ACCOUNT_INVALID",
                            format!(
                                "Review the {key} mapping in Finance; its category and currency must match."
                            ),
                        ));
                    }
                    let id: String = existing.try_get("id")?;
                    resolved.push((key, id));
                } else {
                    // Retained `finance_hotel_account` creation.
                    let id_row = sqlx::query("SELECT gen_random_uuid()::text AS id")
                        .fetch_one(&mut *connection)
                        .await?;
                    let id: String = id_row.try_get("id")?;
                    let now = now_ms();
                    let changed = sqlx::query(
                        "INSERT INTO finance_accounts\
                         (id,chart_id,company_id,code,name,category,currency,\
                         is_control,control_kind,created_at,updated_at) \
                         VALUES($1,$2,$3,$4,$5,$6,'THB',$7,$8,$9,$10)",
                    )
                    .bind(&id)
                    .bind(&input.chart_id)
                    .bind(company_id)
                    .bind(account_code(key))
                    .bind(format!("Hotel {key}"))
                    .bind(category)
                    .bind(i64::from(key == "bank"))
                    .bind(if key == "bank" { "bank" } else { "none" })
                    .bind(now)
                    .bind(now)
                    .execute(&mut *connection)
                    .await?
                    .rows_affected();
                    if changed != 1 {
                        return Err(bad(
                            "PMS_ACCOUNT_INVALID",
                            "Review the account mapping in Finance; its category and currency must match.",
                        ));
                    }
                    resolved.push((key, id));
                }
            }
            Ok(PmsAccountingSaveInput {
                chart_id: input.chart_id.clone(),
                accounts: accounts_from(&resolved),
                tax_bps: input.tax_bps,
                service_bps: input.service_bps,
                tax_inclusive: input.tax_inclusive,
                advance_tax: input.advance_tax,
            })
        })
    }

    fn validate_references<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        facts: &'a PmsPropertyReferenceFacts,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let Some(connection) = connection else {
                return Err(Error::from(PersistenceError::new(
                    "PMS_PROPERTY_CONNECTION_REQUIRED",
                )));
            };
            serializable(&mut *connection).await?;
            // Retained party scope over the property's rate/credit
            // records (`PG_PARTY_CUSTOMER_SQL`): an active customer
            // party of this company in the property currency.
            let parties = sqlx::query_scalar::<_, String>(
                "SELECT DISTINCT data_json::jsonb->>'partyId' FROM pms_records \
                 WHERE property_id=$1 AND kind IN ('rate','credit') \
                 AND COALESCE(data_json::jsonb->>'partyId','')<>'' ORDER BY 1",
            )
            .bind(&facts.property_id)
            .fetch_all(&mut *connection)
            .await?;
            self.require_shared("PMS_PROPERTY_FINANCE_OWNER_REQUIRED")?;
            for party in &parties {
                let row = sqlx::query(
                    "SELECT 1 FROM finance_parties WHERE id=$1 AND company_id=$2 \
                     AND kind='customer' AND status='active' AND currency=$3 \
                     AND person_id IS NULL",
                )
                .bind(party)
                .bind(&facts.company_id)
                .bind(&facts.currency)
                .fetch_optional(&mut *connection)
                .await?;
                if row.is_none() {
                    return Err(bad(
                        "PMS_PARTY_INVALID",
                        "Company/agent must be an active customer in this company",
                    ));
                }
            }
            // Retained item scope (`commerce_rd_pms_product_warehouse_scope`):
            // an active product in an active warehouse of this branch.
            let items = sqlx::query(
                "SELECT DISTINCT data_json::jsonb->>'warehouseId' AS warehouse_id, \
                 data_json::jsonb->>'productId' AS product_id FROM pms_records \
                 WHERE property_id=$1 AND kind='item'",
            )
            .bind(&facts.property_id)
            .fetch_all(&mut *connection)
            .await?;
            for item in &items {
                let warehouse_id: Option<String> = item.try_get("warehouse_id")?;
                let product_id: Option<String> = item.try_get("product_id")?;
                let row = sqlx::query(
                    "SELECT 1 FROM commerce_products p JOIN commerce_warehouses w \
                     ON w.id=$1 WHERE p.id=$2 AND p.company_id=$3 \
                     AND w.company_id=p.company_id AND w.branch_id=$4 \
                     AND p.status='active' AND w.status='active'",
                )
                .bind(warehouse_id.unwrap_or_default())
                .bind(product_id.unwrap_or_default())
                .bind(&facts.company_id)
                .bind(&facts.branch_id)
                .fetch_optional(&mut *connection)
                .await?;
                if row.is_none() {
                    return Err(bad(
                        "PMS_ITEM_SCOPE",
                        "Product and warehouse must belong to this company and branch",
                    ));
                }
            }
            Ok(())
        })
    }

    fn validate_setup<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        _property_id: &'a str,
        company_id: &'a str,
        validation: &'a PmsPropertySetupValidation,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let Some(connection) = connection else {
                return Err(Error::from(PersistenceError::new(
                    "PMS_PROPERTY_CONNECTION_REQUIRED",
                )));
            };
            serializable(&mut *connection).await?;
            self.require_shared("PMS_PROPERTY_FINANCE_OWNER_REQUIRED")?;
            // Retained `validSetup` chart probe (`PG_CHART_ACTIVE_SQL`).
            let chart = sqlx::query(
                "SELECT id FROM finance_charts WHERE id=$1 AND company_id=$2 \
                 AND status='active' AND base_currency=$3",
            )
            .bind(&validation.chart_id)
            .bind(company_id)
            .bind(&validation.currency)
            .fetch_optional(&mut *connection)
            .await?;
            if chart.is_none() {
                return Err(bad(
                    "PMS_CHART_INVALID",
                    "Select this company's THB chart of accounts",
                ));
            }
            if !accounts_distinct(&validation.accounts) {
                return Err(bad(
                    "PMS_ACCOUNTS_DISTINCT",
                    "Configure a separate control account for each category",
                ));
            }
            // Retained `finance_lock_accounts_category_rows` per kind.
            for (kind, id) in validation.accounts.pairs() {
                let category = account_category(kind);
                let row = sqlx::query(
                    "SELECT category FROM finance_accounts WHERE id=$1 \
                     AND company_id=$2 AND chart_id=$3 AND currency=$4 \
                     AND status='active' FOR SHARE",
                )
                .bind(id)
                .bind(company_id)
                .bind(&validation.chart_id)
                .bind(&validation.currency)
                .fetch_optional(&mut *connection)
                .await?;
                let found = row
                    .as_ref()
                    .map(|row| row.try_get::<String, _>("category"))
                    .transpose()?;
                if found.as_deref() != Some(category) {
                    return Err(bad_key(
                        "PMS_ACCOUNT_INVALID",
                        format!("Account {kind} must be {category} in the same chart and currency"),
                    ));
                }
            }
            // Retained `finance_rd_pms_revenue_account` fee probe. The
            // booking-fees object existing at all (even with an empty
            // account) is the retained trigger.
            if let Some(account) = &validation.booking_fees_account {
                let row = sqlx::query(
                    "SELECT id FROM finance_accounts WHERE id=$1 AND company_id=$2 \
                     AND chart_id=$3 AND currency=$4 AND category='revenue' \
                     AND status='active'",
                )
                .bind(account)
                .bind(company_id)
                .bind(&validation.chart_id)
                .bind(&validation.currency)
                .fetch_optional(&mut *connection)
                .await?;
                if row.is_none() {
                    return Err(bad(
                        "PMS_FEE_ACCOUNT_INVALID",
                        "Cancellation fees require a separate active revenue account in the company chart",
                    ));
                }
            }
            // Retained `account_liability` guard (`PG_ACCOUNT_LIABILITY_SQL`)
            // for both online accounts whenever the object exists.
            if validation.online_refund_payable.is_some() || validation.online_unallocated.is_some()
            {
                for id in [
                    validation
                        .online_refund_payable
                        .as_deref()
                        .unwrap_or_default(),
                    validation.online_unallocated.as_deref().unwrap_or_default(),
                ] {
                    let row = sqlx::query(
                        "SELECT id FROM finance_accounts WHERE id=$1 AND company_id=$2 \
                         AND chart_id=$3 AND currency=$4 AND category='liability' \
                         AND status='active'",
                    )
                    .bind(id)
                    .bind(company_id)
                    .bind(&validation.chart_id)
                    .bind(&validation.currency)
                    .fetch_optional(&mut *connection)
                    .await?;
                    if row.is_none() {
                        return Err(bad(
                            "PMS_ONLINE_ACCOUNT_INVALID",
                            "Online refund and unallocated accounts must be active company liability accounts",
                        ));
                    }
                }
            }
            Ok(())
        })
    }

    fn booking_publish_gates<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        facts: &'a PmsBookingPublishFacts,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let Some(connection) = connection else {
                return Err(Error::from(PersistenceError::new(
                    "PMS_PROPERTY_CONNECTION_REQUIRED",
                )));
            };
            serializable(&mut *connection).await?;
            let mut gate = booking_gate(&facts.config_json)?;
            if !gate.published {
                return Ok(());
            }
            // Property images target this property; room images were
            // parsed with their room-type id already in place.
            for image in gate.images.iter_mut() {
                if image.0 == "pms_property" {
                    image.1 = facts.property_id.clone();
                }
            }
            if !env_set("RESEND_API_KEY") || !env_set("RESEND_FROM") {
                return Err(bad(
                    "PMS_EMAIL_REQUIRED",
                    "Configure booking email delivery before publishing",
                ));
            }
            let mut fee_positive = false;
            let mut method_gated = false;
            if !gate.rate_ids.is_empty() {
                let rows = sqlx::query(
                    "SELECT id,data_json FROM pms_records \
                     WHERE property_id=$1 AND kind='rate' AND id=ANY($2)",
                )
                .bind(&facts.property_id)
                .bind(&gate.rate_ids)
                .fetch_all(&mut *connection)
                .await?;
                let mut rates: HashMap<String, String> = HashMap::new();
                for row in &rows {
                    let id: String = row.try_get("id")?;
                    let data_json: String = row.try_get("data_json")?;
                    rates.insert(id, data_json);
                }
                for id in &gate.rate_ids {
                    let Some(data_json) = rates.get(id) else {
                        return Err(Error::from(not_found()));
                    };
                    let (fee, gated) = rate_facts(data_json)?;
                    fee_positive |= fee;
                    method_gated |= gated;
                }
            }
            if fee_positive && !gate.fee_approved {
                return Err(bad(
                    "PMS_FEE_ACCOUNT_REQUIRED",
                    "Finance must approve cancellation fee accounting before publishing these rates",
                ));
            }
            // Retained `RD_FILES_PMS_APPROVED_PUBLICATION` per image.
            for (target_type, target_id, publication_id) in &gate.images {
                let row = sqlx::query(
                    "SELECT id FROM attachment_publications WHERE id=$1 \
                     AND company_id=$2 AND target_type=$3 AND target_id=$4 \
                     AND state='approved'",
                )
                .bind(publication_id)
                .bind(&facts.company_id)
                .bind(target_type)
                .bind(target_id)
                .fetch_optional(&mut *connection)
                .await?;
                if row.is_none() {
                    return Err(bad(
                        "PMS_IMAGE_NOT_PUBLIC",
                        "Choose independently approved booking images from this hotel or room type",
                    ));
                }
            }
            if method_gated {
                if !gate.online_approved {
                    return Err(bad(
                        "PMS_ONLINE_ACCOUNTING_REQUIRED",
                        "Finance must approve online liability accounts before publishing prepaid rates",
                    ));
                }
                self.require_shared("PMS_PROPERTY_POS_OWNER_REQUIRED")?;
                // Retained `pms_readposconnectionsaccount_535`.
                let row = sqlx::query(
                    "SELECT account_id,livemode FROM pos_connections \
                     WHERE company_id=$1 AND state='ready' \
                     AND charges_enabled=true AND payouts_enabled=true \
                     AND (card_enabled=true OR promptpay_enabled=true)",
                )
                .bind(&facts.company_id)
                .fetch_optional(&mut *connection)
                .await?;
                let live = match &row {
                    None => {
                        return Err(bad(
                            "PMS_PAYMENT_UNAVAILABLE",
                            "Complete Company Stripe sandbox setup before publishing prepaid rates",
                        ));
                    }
                    Some(row) => row.try_get::<bool, _>("livemode")?,
                };
                if live && !env_is("PMS_STRIPE_LIVE_ENABLED", "true") {
                    return Err(bad(
                        "PMS_PAYMENT_UNAVAILABLE",
                        "Complete Company Stripe sandbox setup before publishing prepaid rates",
                    ));
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_ports<T: PmsPropertyPorts>() {}

    fn account_ids(prefix: &str) -> PmsAccountIds {
        let make = |key: &str| format!("{prefix}-{key}");
        PmsAccountIds {
            cash: make("cash"),
            bank: make("bank"),
            edc: make("edc"),
            receivable: make("receivable"),
            advance: make("advance"),
            deposit: make("deposit"),
            revenue: make("revenue"),
            service: make("service"),
            tax: make("tax"),
            prepaid_tax: make("prepaidTax"),
            inventory: make("inventory"),
            consumption: make("consumption"),
            commission: make("commission"),
            cash_difference: make("cashDifference"),
        }
    }

    #[test]
    fn pg_ports_satisfy_the_trait() {
        assert_ports::<PgPmsPropertyPorts>();
    }

    #[test]
    fn retained_categories_and_codes() {
        assert_eq!(account_category("revenue"), "revenue");
        assert_eq!(account_category("service"), "revenue");
        assert_eq!(account_category("advance"), "liability");
        assert_eq!(account_category("deposit"), "liability");
        assert_eq!(account_category("tax"), "liability");
        assert_eq!(account_category("consumption"), "expense");
        assert_eq!(account_category("commission"), "expense");
        assert_eq!(account_category("cashDifference"), "expense");
        assert_eq!(account_category("cash"), "asset");
        assert_eq!(account_category("prepaidTax"), "asset");
        assert_eq!(account_code("cash"), "PMS-CASH");
        assert_eq!(account_code("edc"), "PMS-EDC");
        assert_eq!(account_code("prepaidTax"), "PMS-PREPAID-TAX");
        assert_eq!(account_code("cashDifference"), "PMS-CASH-DIFFERENCE");
    }

    #[test]
    fn selected_mapping_is_last_wins_and_empty_is_absent() {
        let pairs = vec![
            ("cash".to_owned(), "acct-old".to_owned()),
            ("bank".to_owned(), "acct-bank".to_owned()),
            ("cash".to_owned(), "acct-new".to_owned()),
            ("edc".to_owned(), String::new()),
        ];
        assert_eq!(selected_account(&pairs, "cash"), Some("acct-new"));
        assert_eq!(selected_account(&pairs, "bank"), Some("acct-bank"));
        assert_eq!(selected_account(&pairs, "edc"), None);
        assert_eq!(selected_account(&pairs, "tax"), None);
        assert!(bootstrap_keys_known(&pairs));
        assert!(!bootstrap_keys_known(&[(
            "equity".to_owned(),
            "acct-1".to_owned()
        )]));
    }

    #[test]
    fn resolved_accounts_assemble_in_order_and_distinctness_trips() {
        let resolved: Vec<(&str, String)> = ACCOUNT_KEYS
            .iter()
            .map(|key| (*key, format!("acct-{key}")))
            .collect();
        let accounts = accounts_from(&resolved);
        assert_eq!(accounts.cash, "acct-cash");
        assert_eq!(accounts.prepaid_tax, "acct-prepaidTax");
        assert_eq!(accounts.cash_difference, "acct-cashDifference");
        assert!(accounts_distinct(&accounts));
        let mut dup = account_ids("acct");
        dup.bank = dup.cash.clone();
        assert!(!accounts_distinct(&dup));
    }

    #[test]
    fn booking_gate_parses_planned_config() {
        let config = json!({
            "bookingFees": {"account": "fee-acct", "approvedBy": "finance-1"},
            "onlineAccounting": {"refundPayable": "r", "unallocated": "u", "approvedBy": null},
            "booking": {
                "published": true,
                "rateIds": ["rate-1"],
                "images": [{"publicationId": "pub-1", "alt": "front"}],
                "roomContent": [
                    {"typeId": "room-type-1", "images": [{"publicationId": "pub-2", "alt": "room"}]},
                    {"typeId": "room-type-2"}
                ]
            }
        })
        .to_string();
        let gate = booking_gate(&config).unwrap();
        assert!(gate.published);
        assert_eq!(gate.rate_ids, ["rate-1"]);
        assert!(gate.fee_approved);
        assert!(!gate.online_approved);
        assert_eq!(
            gate.images,
            [
                ("pms_property".to_owned(), String::new(), "pub-1".to_owned()),
                (
                    "pms_room_type".to_owned(),
                    "room-type-1".to_owned(),
                    "pub-2".to_owned()
                ),
            ]
        );
        // No booking section reads as unpublished, mirroring
        // `booking?.published`.
        assert!(!booking_gate("{}").unwrap().published);
        assert!(!booking_gate("{\"booking\":null}").unwrap().published);
        // Malformed config fails closed, never grants.
        let code = |config: &str| match booking_gate(config).unwrap_err() {
            PgTransactionError::Business(error) => error.code,
            PgTransactionError::Persistence(error) => error.code,
        };
        assert_eq!(
            code("{\"booking\":{\"published\":\"yes\"}}"),
            "PMS_PROPERTY_RECORD_INVALID"
        );
        assert_eq!(code("not json"), "PMS_PROPERTY_RECORD_INVALID");
    }

    #[test]
    fn rate_collection_facts_gate_fail_closed() {
        assert_eq!(rate_facts("{}").unwrap(), (false, false));
        assert_eq!(rate_facts("{\"collection\":null}").unwrap(), (false, false));
        assert_eq!(
            rate_facts("{\"collection\":{\"cancellationFeePercent\":5,\"method\":\"card\"}}")
                .unwrap(),
            (true, true)
        );
        assert_eq!(
            rate_facts(
                "{\"collection\":{\"cancellationFeePercent\":0,\"method\":\"pay_at_hotel\"}}"
            )
            .unwrap(),
            (false, false)
        );
        assert_eq!(
            rate_facts("{\"collection\":{\"cancellationFeePercent\":null,\"method\":\"\"}}")
                .unwrap(),
            (false, false)
        );
        // A present non-numeric fee percent cannot prove "no fee".
        assert_eq!(
            rate_facts("{\"collection\":{\"cancellationFeePercent\":\"5\"}}").unwrap(),
            (true, false)
        );
    }

    #[test]
    fn split_mode_blocks_foreign_owner_probes_and_legacy_keeps_them() {
        let legacy = PgPmsPropertyPorts::new();
        assert_eq!(legacy.mode(), PmsReadMode::LegacyShared);
        assert!(legacy.require_shared("PMS_PROPERTY_FINANCE_OWNER_REQUIRED").is_ok());
        assert!(legacy.require_shared("PMS_PROPERTY_POS_OWNER_REQUIRED").is_ok());
        let split = PgPmsPropertyPorts::with_mode(PmsReadMode::Split);
        assert_eq!(split.mode(), PmsReadMode::Split);
        let code = |result: Result<(), Error>| match result.unwrap_err() {
            PgTransactionError::Persistence(error) => error.code,
            PgTransactionError::Business(error) => error.code,
        };
        assert_eq!(
            code(split.require_shared("PMS_PROPERTY_FINANCE_OWNER_REQUIRED")),
            "PMS_PROPERTY_FINANCE_OWNER_REQUIRED"
        );
        assert_eq!(
            code(split.require_shared("PMS_PROPERTY_POS_OWNER_REQUIRED")),
            "PMS_PROPERTY_POS_OWNER_REQUIRED"
        );
    }
}
