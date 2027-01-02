//! Native Legal record writes for the retained catch-all POST slice:
//! `settings`, `create` and `update` (TS source
//! `application/service.ts` `legalCommand`).
//!
//! Permission, scope, input bounds, requester gates and replay run here
//! before any port call. Persistence, guards, receipt, audit and outbox
//! stay in the PostgreSQL adapter's one transaction; creation delegates
//! to the existing `PgLegalOperationsWrite::create_record` unit, which
//! already carries the retained create inserts and `legal.create`
//! receipt. The TS `productionFeatureGuard` step is not ported here: the
//! existing Rust record paths (`PgLegalRecords` commit and
//! `create_record`) likewise carry no feature-rollout guard, so rollout
//! gating stays with the composition/purchase boundary.
use crate::{
    application::operations::{OperationsError, OperationsFuture},
    domain::{
        auxiliary::LegalAuxiliaryActor,
        legal_records::{LegalRecord, sha256_hex},
        operations::parse_item_input,
    },
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};

pub const SETTINGS_OPERATION: &str = "legal.settings";
pub const CREATE_OPERATION: &str = "legal.create";
pub const UPDATE_OPERATION: &str = "legal.update";
const MANAGE_PERMISSION: &str = "legal.manage";
const CREATE_PERMISSION: &str = "legal.create";
const EDIT_PERMISSION: &str = "legal.edit";

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn invalid(message: impl Into<String>) -> BusinessError {
    let message: &'static str = Box::leak(message.into().into_boxed_str());
    BusinessError::new(FailureKind::InvalidInput, "LEGAL_INVALID", message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn short_hash(value: &str) -> String {
    sha256_hex(value.as_bytes())[..32].to_owned()
}

fn integer(raw: &Value, field: &str, message: &'static str) -> Result<i64, BusinessError> {
    raw.get(field)
        .and_then(Value::as_i64)
        .filter(|value| {
            raw.get(field)
                .and_then(Value::as_f64)
                .is_some_and(|number| number.fract() == 0.0 && number == *value as f64)
        })
        .filter(|value| *value > 0)
        .ok_or_else(|| invalid(message))
}

/// JS `String(value)` for the scalar shapes `parse_item_input` admits.
fn js_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn advice_present(data: &Value) -> bool {
    match data.get("advice") {
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(_) => true,
        None => false,
    }
}

/// The three retained record-write commands. Item payloads stay raw here:
/// the retained order validates them only after the enabled/access gates.
#[derive(Clone, Debug)]
pub enum LegalRecordsWriteCommand {
    Settings {
        enabled: bool,
        ai_enabled: bool,
        reminder_days: Option<Vec<i64>>,
    },
    Create {
        item: Value,
    },
    Update {
        id: String,
        expected_version: i64,
        item: Value,
    },
}

impl LegalRecordsWriteCommand {
    pub fn operation(&self) -> &'static str {
        match self {
            Self::Settings { .. } => SETTINGS_OPERATION,
            Self::Create { .. } => CREATE_OPERATION,
            Self::Update { .. } => UPDATE_OPERATION,
        }
    }
}

/// Parse the retained settings wire (`enabled`, optional `aiEnabled`,
/// optional `reminderDays` 1..=20 integers in 1..=365).
fn parse_settings(raw: &Value) -> Result<LegalRecordsWriteCommand, BusinessError> {
    let enabled = raw
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| invalid("Use a valid Legal settings request."))?;
    let ai_enabled = match raw.get("aiEnabled") {
        None => false,
        Some(Value::Bool(value)) => *value,
        _ => return Err(invalid("Use a valid Legal settings request.")),
    };
    let reminder_days = match raw.get("reminderDays") {
        None | Some(Value::Null) => None,
        Some(Value::Array(days)) => {
            if days.is_empty() || days.len() > 20 {
                return Err(invalid("Use a valid Legal settings request."));
            }
            let mut parsed = Vec::with_capacity(days.len());
            for day in days {
                let day = day
                    .as_i64()
                    .filter(|value| (1..=365).contains(value))
                    .ok_or_else(|| invalid("Use a valid Legal settings request."))?;
                parsed.push(day);
            }
            Some(parsed)
        }
        _ => return Err(invalid("Use a valid Legal settings request.")),
    };
    Ok(LegalRecordsWriteCommand::Settings {
        enabled,
        ai_enabled,
        reminder_days,
    })
}

/// Dispatch on `action` without validating item payloads yet (the
/// retained route checks enabled/access before `parseItem`).
pub fn parse_records_write_command(raw: &Value) -> Result<LegalRecordsWriteCommand, BusinessError> {
    match raw.get("action").and_then(Value::as_str) {
        Some("settings") => parse_settings(raw),
        Some("create") => Ok(LegalRecordsWriteCommand::Create {
            item: raw.get("item").cloned().unwrap_or(Value::Null),
        }),
        Some("update") => {
            let id = raw
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| invalid("Use a valid Legal record update."))?
                .to_owned();
            let expected_version =
                integer(raw, "expectedVersion", "Use a valid Legal record update.")?;
            Ok(LegalRecordsWriteCommand::Update {
                id,
                expected_version,
                item: raw.get("item").cloned().unwrap_or(Value::Null),
            })
        }
        _ => Err(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Unknown Legal action.",
        )),
    }
}

/// One serializable Legal record-write unit. Every method borrows the
/// caller's connection; none opens an independent transaction.
pub trait LegalRecordsWritePorts {
    /// Retained `access(id, permission)` with subtype data merged.
    fn access<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        permission: &'a str,
    ) -> OperationsFuture<'a, LegalRecord>;
    #[allow(clippy::too_many_arguments)]
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        raw: &'a Value,
    ) -> OperationsFuture<'a, Option<Value>>;
    fn enabled<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor) -> OperationsFuture<'a, bool>;
    /// Retained `eligible(user, scope)`: an active person in the scope.
    #[allow(clippy::too_many_arguments)]
    fn eligible<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        user_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> OperationsFuture<'a, bool>;
    fn manager_available<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
    ) -> OperationsFuture<'a, bool>;
    fn company_lock<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor) -> OperationsFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn configure_settings<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        enabled: bool,
        ai_enabled: bool,
        reminder_days_json: Option<&'a str>,
    ) -> OperationsFuture<'a, ()>;
    /// Retained create unit (record, subtype, members, routing, event,
    /// `legal.create` receipt) over the parsed item.
    #[allow(clippy::too_many_arguments)]
    fn create_record<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        item: &'a Value,
        now: i64,
    ) -> OperationsFuture<'a, Value>;
    /// Company/files locks, enabled, destruction-frozen and the
    /// visible-current version check at `version`.
    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        version: i64,
    ) -> OperationsFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn person_guard<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        user_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> OperationsFuture<'a, ()>;
    fn update_record<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        item: &'a Value,
    ) -> OperationsFuture<'a, ()>;
    fn update_subtype<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        kind: &'a str,
        id: &'a str,
        data_json: &'a str,
    ) -> OperationsFuture<'a, ()>;
    fn retain_owner_membership<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        owner_id: &'a str,
    ) -> OperationsFuture<'a, ()>;
    fn advance_record<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        state: &'a str,
        now: i64,
    ) -> OperationsFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn event<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        event_id: &'a str,
        item_id: &'a str,
        action: &'a str,
        note: &'a str,
        version: i64,
        now: i64,
    ) -> OperationsFuture<'a, ()>;
    /// Hold-target expansion plus member notices (the retained
    /// `expandHoldTargets` + `notifyHoldTargets` pair).
    fn expand_hold_targets<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
    ) -> OperationsFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn commit_receipt<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        version: i64,
        result: Value,
        now: i64,
    ) -> OperationsFuture<'a, Value>;
}

fn require(actor: &LegalAuxiliaryActor, permission: &str) -> Result<(), BusinessError> {
    if actor.can(permission) {
        Ok(())
    } else {
        Err(forbidden(
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        ))
    }
}

const PERSON_INVALID: &str =
    "Choose an active person with access to this Company and record scope.";

/// Execute `settings`: `legal.manage` at Company scope, replay, company
/// lock, configure, then the `legal.settings` receipt at version 1. The
/// result is `{id: companyId, version: 1}`.
pub async fn execute_settings_command<P: LegalRecordsWritePorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    require(actor, MANAGE_PERMISSION).map_err(OperationsError::from)?;
    if !actor.company_scoped() {
        return Err(forbidden(
            "LEGAL_SCOPE",
            "Company settings require a Holding assignment.",
        )
        .into());
    }
    let LegalRecordsWriteCommand::Settings {
        enabled,
        ai_enabled,
        reminder_days,
    } = parse_settings(raw).map_err(OperationsError::from)?
    else {
        return Err(invalid("Use a valid Legal settings request.").into());
    };
    let company = actor.company_id.as_str();
    if let Some(prior) = ports
        .replay(actor, key, request_hash, SETTINGS_OPERATION, company, raw)
        .await?
    {
        return Ok(prior);
    }
    ports.company_lock(actor).await?;
    let reminder_json = reminder_days.map(|days| {
        let mut unique: Vec<i64> = days;
        unique.sort_unstable_by(|a, b| b.cmp(a));
        unique.dedup();
        serde_json::to_string(&unique).unwrap_or_else(|_| "[]".to_owned())
    });
    ports
        .configure_settings(actor, enabled, ai_enabled, reminder_json.as_deref())
        .await?;
    ports
        .commit_receipt(
            actor,
            key,
            request_hash,
            SETTINGS_OPERATION,
            company,
            1,
            json!({"id": company, "version": 1}),
            now,
        )
        .await
}

fn item_text<'a>(item: &'a Value, field: &str) -> &'a str {
    item.get(field).and_then(Value::as_str).unwrap_or_default()
}

/// Execute `create`: `legal.create`, enabled, parsed item, eligible
/// owner/escalation, requester scope, replay, manager routing, then the
/// create unit under the command key as the new record id.
pub async fn execute_create_command<P: LegalRecordsWritePorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    require(actor, CREATE_PERMISSION).map_err(OperationsError::from)?;
    if !ports.enabled(actor).await? {
        return Err(conflict("LEGAL_DISABLED", "Enable Legal for this Company first.").into());
    }
    let raw_item = raw.get("item").cloned().unwrap_or(Value::Null);
    let item =
        parse_item_input(&raw_item).map_err(|message| OperationsError::from(invalid(message)))?;
    let owner_id = item_text(&item, "ownerId").to_owned();
    let branch = actor.branch_id.as_ref().map(|v| v.as_str());
    let department = actor.department_id.as_ref().map(|v| v.as_str());
    if !ports.eligible(actor, &owner_id, branch, department).await? {
        return Err(invalid(PERSON_INVALID).into());
    }
    let escalation = if item_text(&item, "kind") == "obligation" {
        let value = js_string(item.get("data").and_then(|d| d.get("escalationOwner")));
        (!value.is_empty()).then_some(value)
    } else {
        None
    };
    if let Some(escalation) = &escalation
        && !ports
            .eligible(actor, escalation, branch, department)
            .await?
    {
        return Err(invalid(PERSON_INVALID).into());
    }
    if actor.is_requester()
        && (item_text(&item, "kind") != "request"
            || owner_id != actor.user_id.as_str()
            || advice_present(item.get("data").unwrap_or(&Value::Null)))
    {
        return Err(forbidden(
            "LEGAL_REQUESTER_SCOPE",
            "Create a request owned by you; the Legal team records advice.",
        )
        .into());
    }
    if let Some(prior) = ports
        .replay(actor, key, request_hash, CREATE_OPERATION, key.as_str(), &item)
        .await?
    {
        return Ok(prior);
    }
    if actor.is_requester() && !ports.manager_available(actor).await? {
        return Err(conflict(
            "LEGAL_ROUTING_UNAVAILABLE",
            "A current Legal Manager must be assigned to this Company before requests can be submitted.",
        )
        .into());
    }
    ports
        .create_record(actor, key, request_hash, &item, now)
        .await
}

/// Execute `update`: `legal.edit` access, replay, version and draft
/// gates, eligible owner/escalation, then record/subtype/membership
/// writes, advance, event, hold expansion and the `legal.update`
/// receipt at version + 1.
pub async fn execute_update_command<P: LegalRecordsWritePorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    let id = raw
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| OperationsError::from(invalid("Use a valid Legal record update.")))?
        .to_owned();
    let expected_version = integer(raw, "expectedVersion", "Use a valid Legal record update.")
        .map_err(OperationsError::from)?;
    let record = ports.access(actor, &id, EDIT_PERMISSION).await?;
    if let Some(prior) = ports
        .replay(actor, key, request_hash, UPDATE_OPERATION, &id, raw)
        .await?
    {
        return Ok(prior);
    }
    if actor.is_requester() && record.state != "draft" {
        return Err(forbidden(
            "LEGAL_REQUESTER_SCOPE",
            "Only your draft question may be changed or submitted.",
        )
        .into());
    }
    if record.version != expected_version {
        return Err(conflict(
            "LEGAL_VERSION_CONFLICT",
            "This record changed. Refresh before saving.",
        )
        .into());
    }
    ports.guard_changes(actor, &id, expected_version).await?;
    let approved_kinds = matches!(record.kind.as_str(), "contract" | "rule" | "template");
    if !matches!(record.state.as_str(), "draft" | "active")
        || (approved_kinds && record.state != "draft")
    {
        return Err(invalid("Return the record to draft before changing approved content.").into());
    }
    let raw_item = raw.get("item").cloned().unwrap_or(Value::Null);
    let item =
        parse_item_input(&raw_item).map_err(|message| OperationsError::from(invalid(message)))?;
    if item_text(&item, "kind") != record.kind {
        return Err(invalid("Record type cannot change.").into());
    }
    if actor.is_requester() {
        let item_data = item.get("data").cloned().unwrap_or(Value::Null);
        let due_date = item.get("dueDate").and_then(Value::as_str);
        let immutable = record.state != "draft"
            || item_text(&item, "ownerId") != record.owner_id
            || js_string(item_data.get("advice")) != js_string(record.data.get("advice"))
            || item_text(&item, "classification") != record.classification
            || item_text(&item, "country") != record.country
            || item_text(&item, "jurisdiction") != record.jurisdiction
            || item_text(&item, "language") != record.language
            || item_text(&item, "currency") != record.currency
            || item_text(&item, "timezone") != record.timezone
            || item_text(&item, "priority") != record.priority
            || due_date != record.due_date.as_deref();
        if immutable {
            return Err(forbidden(
                "LEGAL_REQUESTER_SCOPE",
                "Only your draft question may be edited.",
            )
            .into());
        }
    }
    let branch = record.branch_id.as_deref();
    let department = record.department_id.as_deref();
    let owner_id = item_text(&item, "ownerId").to_owned();
    if !ports.eligible(actor, &owner_id, branch, department).await? {
        return Err(invalid(PERSON_INVALID).into());
    }
    let escalation = if record.kind == "obligation" {
        let value = js_string(item.get("data").and_then(|d| d.get("escalationOwner")));
        (!value.is_empty()).then_some(value)
    } else {
        None
    };
    if let Some(escalation) = &escalation
        && !ports
            .eligible(actor, escalation, branch, department)
            .await?
    {
        return Err(invalid(PERSON_INVALID).into());
    }
    ports
        .person_guard(actor, &owner_id, branch, department)
        .await?;
    if let Some(escalation) = &escalation
        && escalation != &owner_id
    {
        ports
            .person_guard(actor, escalation, branch, department)
            .await?;
    }
    ports.update_record(actor, &id, &item).await?;
    let data_json = item
        .get("data")
        .map(Value::to_string)
        .unwrap_or_else(|| "{}".to_owned());
    ports
        .update_subtype(actor, &record.kind, &id, &data_json)
        .await?;
    ports.retain_owner_membership(actor, &id, &owner_id).await?;
    ports
        .advance_record(actor, &id, &record.state.clone(), now)
        .await?;
    let event_id = format!("legal-event-{}", short_hash(key.as_str()));
    ports
        .event(
            actor,
            &event_id,
            &id,
            "update",
            "",
            expected_version + 1,
            now,
        )
        .await?;
    ports.expand_hold_targets(actor).await?;
    ports
        .commit_receipt(
            actor,
            key,
            request_hash,
            UPDATE_OPERATION,
            &id,
            expected_version + 1,
            json!({"id": id, "version": expected_version + 1, "state": record.state}),
            now,
        )
        .await
}

/// Dispatch one parsed record-write command inside the caller's unit.
pub async fn execute_records_write_command<P: LegalRecordsWritePorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    match parse_records_write_command(raw).map_err(OperationsError::from)? {
        LegalRecordsWriteCommand::Settings { .. } => {
            execute_settings_command(ports, actor, key, request_hash, raw, now).await
        }
        LegalRecordsWriteCommand::Create { .. } => {
            execute_create_command(ports, actor, key, request_hash, raw, now).await
        }
        LegalRecordsWriteCommand::Update { .. } => {
            execute_update_command(ports, actor, key, request_hash, raw, now).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };

    fn actor(permissions: &[&str], role: &str) -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user-1").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            department_id: None,
            role: role.into(),
            permissions: permissions.iter().map(|v| (*v).to_owned()).collect(),
        }
    }

    fn record() -> LegalRecord {
        LegalRecord {
            id: "item-1".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            kind: "matter".into(),
            title: "Matter".into(),
            description: String::new(),
            classification: "internal".into(),
            country: "TH".into(),
            jurisdiction: "Thailand".into(),
            language: "th".into(),
            currency: "THB".into(),
            timezone: "Asia/Bangkok".into(),
            priority: "normal".into(),
            due_date: None,
            owner_id: "user-1".into(),
            created_by: "user-1".into(),
            state: "draft".into(),
            version: 2,
            created_at: 0,
            updated_at: 0,
            data: json!({}),
        }
    }

    #[derive(Default)]
    struct Fake {
        calls: Vec<&'static str>,
        enabled: bool,
        replay: Option<Value>,
        replay_actor: Option<LegalAuxiliaryActor>,
        replay_operation: Option<String>,
        replay_aggregate: Option<String>,
        commit_operation: Option<String>,
        commit_aggregate: Option<String>,
        record: Option<LegalRecord>,
        configured: Option<(bool, bool, Option<String>)>,
    }

    impl Fake {
        fn code(error: &OperationsError) -> &'static str {
            match error {
                OperationsError::Business(error) => error.code,
                OperationsError::Persistence(_) => "persistence",
            }
        }
    }

    impl LegalRecordsWritePorts for Fake {
        fn access<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: &'a str,
        ) -> OperationsFuture<'a, LegalRecord> {
            self.calls.push("access");
            let found = self.record.take();
            Box::pin(async move {
                found.ok_or_else(|| {
                    OperationsError::from(BusinessError::new(
                        FailureKind::NotFound,
                        "LEGAL_NOT_FOUND",
                        "gone",
                    ))
                })
            })
        }
        fn replay<'a>(
            &'a mut self,
            actor: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: &'a str,
            operation: &'a str,
            aggregate: &'a str,
            _: &'a Value,
        ) -> OperationsFuture<'a, Option<Value>> {
            self.calls.push("replay");
            self.replay_actor = Some(actor.clone());
            self.replay_operation = Some(operation.to_owned());
            self.replay_aggregate = Some(aggregate.to_owned());
            let prior = self.replay.take();
            Box::pin(async move { Ok(prior) })
        }
        fn enabled<'a>(&'a mut self, _: &'a LegalAuxiliaryActor) -> OperationsFuture<'a, bool> {
            self.calls.push("enabled");
            let enabled = self.enabled;
            Box::pin(async move { Ok(enabled) })
        }
        fn eligible<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: Option<&'a str>,
            _: Option<&'a str>,
        ) -> OperationsFuture<'a, bool> {
            self.calls.push("eligible");
            Box::pin(async move { Ok(true) })
        }
        fn manager_available<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
        ) -> OperationsFuture<'a, bool> {
            self.calls.push("manager");
            Box::pin(async move { Ok(true) })
        }
        fn company_lock<'a>(&'a mut self, _: &'a LegalAuxiliaryActor) -> OperationsFuture<'a, ()> {
            self.calls.push("lock");
            Box::pin(async move { Ok(()) })
        }
        fn configure_settings<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            enabled: bool,
            ai_enabled: bool,
            reminder_days_json: Option<&'a str>,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("configure");
            self.configured = Some((enabled, ai_enabled, reminder_days_json.map(str::to_owned)));
            Box::pin(async move { Ok(()) })
        }
        fn create_record<'a>(
            &'a mut self,
            actor: &'a LegalAuxiliaryActor,
            key: &'a CommandKey,
            _: &'a str,
            _: &'a Value,
            _: i64,
        ) -> OperationsFuture<'a, Value> {
            self.calls.push("create");
            let _ = actor;
            let id = key.as_str().to_owned();
            Box::pin(async move { Ok(json!({"id": id, "version": 1})) })
        }
        fn guard_changes<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: i64,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("guard");
            Box::pin(async move { Ok(()) })
        }
        fn person_guard<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: Option<&'a str>,
            _: Option<&'a str>,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("person_guard");
            Box::pin(async move { Ok(()) })
        }
        fn update_record<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: &'a Value,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("update_record");
            Box::pin(async move { Ok(()) })
        }
        fn update_subtype<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("update_subtype");
            Box::pin(async move { Ok(()) })
        }
        fn retain_owner_membership<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: &'a str,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("retain");
            Box::pin(async move { Ok(()) })
        }
        fn advance_record<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: &'a str,
            _: i64,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("advance");
            Box::pin(async move { Ok(()) })
        }
        fn event<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: i64,
            _: i64,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("event");
            Box::pin(async move { Ok(()) })
        }
        fn expand_hold_targets<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("expand");
            Box::pin(async move { Ok(()) })
        }
        fn commit_receipt<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: &'a str,
            operation: &'a str,
            aggregate: &'a str,
            _: i64,
            result: Value,
            _: i64,
        ) -> OperationsFuture<'a, Value> {
            self.calls.push("commit");
            self.commit_operation = Some(operation.to_owned());
            self.commit_aggregate = Some(aggregate.to_owned());
            Box::pin(async move { Ok(result) })
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("records-write-key-1").unwrap()
    }

    #[tokio::test]
    async fn settings_checks_permission_and_scope_before_ports() {
        let mut ports = Fake::default();
        let raw = json!({"action": "settings", "enabled": true});
        let denied = execute_settings_command(
            &mut ports,
            &actor(&["legal.read"], "legal_manager"),
            &key(),
            "hash",
            &raw,
            1000,
        )
        .await
        .unwrap_err();
        assert_eq!(Fake::code(&denied), "PERMISSION_REQUIRED");
        assert!(ports.calls.is_empty());

        let mut scoped = actor(&["legal.manage"], "legal_manager");
        scoped.branch_id = Some(RecordId::new("branch-1").unwrap());
        let scoped_err = execute_settings_command(&mut ports, &scoped, &key(), "hash", &raw, 1000)
            .await
            .unwrap_err();
        assert_eq!(Fake::code(&scoped_err), "LEGAL_SCOPE");
        assert!(ports.calls.is_empty());
    }

    #[tokio::test]
    async fn settings_dedupes_reminders_and_commits_once() {
        let mut ports = Fake::default();
        let raw = json!({
            "action": "settings", "enabled": true, "aiEnabled": true,
            "reminderDays": [7, 90, 7, 30]
        });
        let result = execute_settings_command(
            &mut ports,
            &actor(&["legal.manage"], "legal_manager"),
            &key(),
            "hash",
            &raw,
            1000,
        )
        .await
        .unwrap();
        assert_eq!(result, json!({"id": "company-1", "version": 1}));
        assert_eq!(ports.calls, ["replay", "lock", "configure", "commit"]);
        assert_eq!(
            ports.configured,
            Some((true, true, Some("[90,30,7]".to_owned())))
        );
    }

    #[tokio::test]
    async fn create_checks_enabled_before_item_parse() {
        let mut ports = Fake {
            enabled: false,
            ..Fake::default()
        };
        let raw = json!({"action": "create", "item": {"kind": "bogus"}});
        let error = execute_create_command(
            &mut ports,
            &actor(&["legal.create"], "legal_manager"),
            &key(),
            "hash",
            &raw,
            1000,
        )
        .await
        .unwrap_err();
        assert_eq!(Fake::code(&error), "LEGAL_DISABLED");
        assert_eq!(ports.calls, ["enabled"]);
    }

    #[tokio::test]
    async fn create_requester_cannot_set_advice() {
        let mut ports = Fake {
            enabled: true,
            ..Fake::default()
        };
        let raw = json!({
            "action": "create",
            "item": {
                "kind": "request", "title": "Advice please", "ownerId": "user-1",
                "data": {"requestType": "advice", "question": "Help?", "advice": "secret"}
            }
        });
        let error = execute_create_command(
            &mut ports,
            &actor(&["legal.create"], "legal_requester"),
            &key(),
            "hash",
            &raw,
            1000,
        )
        .await
        .unwrap_err();
        assert_eq!(Fake::code(&error), "LEGAL_REQUESTER_SCOPE");
    }

    #[tokio::test]
    async fn update_happy_path_writes_in_retained_order() {
        let mut ports = Fake {
            record: Some(record()),
            ..Fake::default()
        };
        let raw = json!({
            "action": "update", "id": "item-1", "expectedVersion": 2,
            "item": {
                "kind": "matter", "title": "Renamed matter", "ownerId": "user-1",
                "data": {"parties": "Acme"}
            }
        });
        let result = execute_update_command(
            &mut ports,
            &actor(&["legal.edit"], "legal_manager"),
            &key(),
            "hash",
            &raw,
            1000,
        )
        .await
        .unwrap();
        assert_eq!(result["version"], 3);
        assert_eq!(
            ports.calls,
            [
                "access",
                "replay",
                "guard",
                "eligible",
                "person_guard",
                "update_record",
                "update_subtype",
                "retain",
                "advance",
                "event",
                "expand",
                "commit"
            ]
        );
    }

    #[tokio::test]
    async fn update_version_conflict_stops_before_guards() {
        let mut ports = Fake {
            record: Some(record()),
            ..Fake::default()
        };
        let raw = json!({
            "action": "update", "id": "item-1", "expectedVersion": 9,
            "item": {
                "kind": "matter", "title": "Renamed matter", "ownerId": "user-1",
                "data": {"parties": "Acme"}
            }
        });
        let error = execute_update_command(
            &mut ports,
            &actor(&["legal.edit"], "legal_manager"),
            &key(),
            "hash",
            &raw,
            1000,
        )
        .await
        .unwrap_err();
        assert_eq!(Fake::code(&error), "LEGAL_VERSION_CONFLICT");
        assert_eq!(ports.calls, ["access", "replay"]);
    }

    fn update_raw() -> Value {
        json!({
            "action": "update", "id": "item-1", "expectedVersion": 2,
            "item": {
                "kind": "matter", "title": "Renamed matter", "ownerId": "user-1",
                "data": {"parties": "Acme"}
            }
        })
    }

    #[tokio::test]
    async fn replay_receives_caller_actor_operation_and_aggregate() {
        let mut ports = Fake {
            record: Some(record()),
            ..Fake::default()
        };
        let home = actor(&["legal.edit"], "legal_manager");
        let result = execute_update_command(
            &mut ports,
            &home,
            &key(),
            "hash",
            &update_raw(),
            1000,
        )
        .await
        .unwrap();
        assert_eq!(result["version"], 3);
        assert_eq!(ports.replay_actor.as_ref(), Some(&home));
        assert_eq!(ports.replay_operation.as_deref(), Some(UPDATE_OPERATION));
        assert_eq!(ports.replay_aggregate.as_deref(), Some("item-1"));
        let mut foreign = home.clone();
        foreign.user_id = UserId::new("user-2").unwrap();
        foreign.company_id = CompanyId::new("company-2").unwrap();
        foreign.assignment_id = AssignmentId::new("assignment-2").unwrap();
        ports.record = Some(record());
        let _ = execute_update_command(
            &mut ports,
            &foreign,
            &key(),
            "hash",
            &update_raw(),
            1000,
        )
        .await;
        assert_eq!(ports.replay_actor.as_ref(), Some(&foreign));
        assert_eq!(ports.replay_operation.as_deref(), Some(UPDATE_OPERATION));
        assert_eq!(ports.replay_aggregate.as_deref(), Some("item-1"));
    }

    #[tokio::test]
    async fn replay_operation_and_aggregate_match_commit() {
        let mut ports = Fake {
            record: Some(record()),
            ..Fake::default()
        };
        assert!(
            execute_update_command(
                &mut ports,
                &actor(&["legal.edit"], "legal_manager"),
                &key(),
                "hash",
                &update_raw(),
                1000,
            )
            .await
            .is_ok()
        );
        assert_eq!(ports.replay_operation, ports.commit_operation);
        assert_eq!(ports.replay_aggregate, ports.commit_aggregate);
        assert_eq!(ports.replay_operation.as_deref(), Some(UPDATE_OPERATION));
        assert_eq!(ports.replay_aggregate.as_deref(), Some("item-1"));
    }
}
