//! Native Legal governance commands: intake forms, intake application and
//! signing authorities.
//!
//! Faithful port of the retained application
//! (`modules/legal/server/src/application/governance.ts`) over the native
//! auxiliary actor. The owner unit stays in the adapter: replay is checked
//! first, Company scope is locked for form changes, item guards are
//! re-checked, and receipt/audit/outbox/version advance/event are written
//! in the same serializable transaction. Business rules live here.
use crate::domain::{
    auxiliary::{LegalAuxiliaryActor, positive_version, validate_reason},
    legal_features::{legal_invalid, valid_calendar_date},
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, IdentifierSource,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, collections::BTreeSet, future::Future, pin::Pin};

pub type GovernanceError = PgTransactionError<BusinessError>;
pub type GovernanceFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, GovernanceError>> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GovernanceAction {
    FormCreate,
    FormApprove,
    IntakeApply,
    AuthorityCreate,
    AuthorityApprove,
    AuthorityRevoke,
}

impl GovernanceAction {
    pub fn parse(action: &str) -> Option<Self> {
        Some(match action {
            "form.create" => Self::FormCreate,
            "form.approve" => Self::FormApprove,
            "intake.apply" => Self::IntakeApply,
            "authority.create" => Self::AuthorityCreate,
            "authority.approve" => Self::AuthorityApprove,
            "authority.revoke" => Self::AuthorityRevoke,
            _ => return None,
        })
    }

    pub fn operation(&self) -> &'static str {
        match self {
            Self::FormCreate => "form.create",
            Self::FormApprove => "form.approve",
            Self::IntakeApply => "intake.apply",
            Self::AuthorityCreate => "authority.create",
            Self::AuthorityApprove => "authority.approve",
            Self::AuthorityRevoke => "authority.revoke",
        }
    }

    pub fn is_form(&self) -> bool {
        matches!(self, Self::FormCreate | Self::FormApprove)
    }

    /// Retained permission mapping: forms are managed, authority approval
    /// is decided, everything else edits.
    pub fn permission(&self) -> &'static str {
        if self.is_form() {
            "legal.manage"
        } else if *self == Self::AuthorityApprove {
            "legal.approve"
        } else {
            "legal.edit"
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GovernanceItemRow {
    pub kind: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GovernanceFormRow {
    pub created_by: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GovernanceApprovedForm {
    pub fields: String,
    pub sla_days: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GovernanceAuthorityRow {
    pub created_by: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct GovernanceFormField {
    pub key: String,
    pub label: String,
    pub required: bool,
    #[serde(rename = "type")]
    pub field_type: String,
}

#[derive(Clone, Debug)]
pub struct GovernanceCommand {
    pub action: GovernanceAction,
    pub id: Option<String>,
    pub expected_version: Option<i64>,
    pub reason: String,
    pub name: Option<String>,
    pub sla_days: Option<i64>,
    pub fields: Option<Vec<GovernanceFormField>>,
    pub form_id: Option<String>,
    pub form_version: Option<i64>,
    pub answers: Option<BTreeMap<String, String>>,
    pub escalation_owner: Option<String>,
    pub user_id: Option<String>,
    pub document_id: Option<String>,
    pub currency: Option<String>,
    pub limit_minor: Option<i64>,
    pub valid_from: Option<String>,
    pub valid_until: Option<String>,
    pub authority_id: Option<String>,
    pub authority_version: Option<i64>,
}

/// One serializable Legal governance unit. Every method borrows the caller's
/// connection; none opens an independent transaction or performs provider work.
#[allow(clippy::too_many_arguments)]
pub trait LegalGovernancePorts {
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        raw: &'a Value,
    ) -> GovernanceFuture<'a, Option<Value>>;
    fn item<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> GovernanceFuture<'a, Option<GovernanceItemRow>>;
    fn same_person<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        user_id: &'a str,
    ) -> GovernanceFuture<'a, bool> {
        Box::pin(async move { Ok(actor.user_id.as_str() == user_id) })
    }
    fn company_lock<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor) -> GovernanceFuture<'a, ()>;
    /// Retained item guards: advisory locks, settings-enabled, no completed
    /// destruction, and the visible item still at the expected version
    /// (with an editor membership when `edit`).
    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        expected_version: i64,
        edit: bool,
    ) -> GovernanceFuture<'a, ()>;
    fn create_form<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a str,
        name: &'a str,
        fields_json: &'a str,
        sla_days: i64,
    ) -> GovernanceFuture<'a, ()>;
    fn form_row<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        form_id: &'a str,
    ) -> GovernanceFuture<'a, Option<GovernanceFormRow>>;
    fn approve_form<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        form_id: &'a str,
        form_version: i64,
    ) -> GovernanceFuture<'a, ()>;
    fn approved_form<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        form_id: &'a str,
    ) -> GovernanceFuture<'a, Option<GovernanceApprovedForm>>;
    fn escalation_member<'a>(
        &'a mut self,
        item_id: &'a str,
        user_id: &'a str,
    ) -> GovernanceFuture<'a, bool>;
    fn apply_intake<'a>(
        &'a mut self,
        form_id: &'a str,
        answers_json: &'a str,
        sla_days: i64,
        escalation_owner: Option<&'a str>,
        item_id: &'a str,
        now: i64,
    ) -> GovernanceFuture<'a, ()>;
    fn authority_document<'a>(
        &'a mut self,
        document_id: &'a str,
        item_id: &'a str,
    ) -> GovernanceFuture<'a, bool>;
    fn signer_access<'a>(
        &'a mut self,
        item_id: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> GovernanceFuture<'a, bool>;
    #[allow(clippy::too_many_arguments)]
    fn create_authority<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a str,
        item_id: &'a str,
        user_id: &'a str,
        document_id: &'a str,
        currency: &'a str,
        limit_minor: i64,
        valid_from: &'a str,
        valid_until: &'a str,
    ) -> GovernanceFuture<'a, ()>;
    fn authority_row<'a>(
        &'a mut self,
        authority_id: &'a str,
        item_id: &'a str,
    ) -> GovernanceFuture<'a, Option<GovernanceAuthorityRow>>;
    fn decide_authority<'a>(
        &'a mut self,
        state: &'a str,
        approved_by: Option<&'a str>,
        authority_id: &'a str,
        authority_version: i64,
    ) -> GovernanceFuture<'a, ()>;
    /// Writes receipt, audit, outbox, the item version advance (compare-and-
    /// swap on the expected version) and the event in the caller's
    /// transaction. `item` is `None` for Company-scope form changes.
    #[allow(clippy::too_many_arguments)]
    fn commit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        version: i64,
        expected_version: Option<i64>,
        item: Option<&'a str>,
        event_id: &'a str,
        note: &'a str,
        result: Value,
        now: i64,
    ) -> GovernanceFuture<'a, Value>;
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("LEGAL_REQUEST_INVALID", message)
}

fn forbidden(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "PERMISSION_REQUIRED", message)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GovernanceWire {
    action: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    expected_version: Option<i64>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    sla_days: Option<Value>,
    #[serde(default)]
    fields: Option<Vec<GovernanceFormField>>,
    #[serde(default)]
    form_id: Option<String>,
    #[serde(default)]
    form_version: Option<i64>,
    #[serde(default)]
    answers: Option<BTreeMap<String, String>>,
    #[serde(default)]
    escalation_owner: Option<String>,
    #[serde(default)]
    user_id: Option<String>,
    #[serde(default)]
    document_id: Option<String>,
    #[serde(default)]
    currency: Option<String>,
    #[serde(default)]
    limit_minor: Option<Value>,
    #[serde(default)]
    valid_from: Option<String>,
    #[serde(default)]
    valid_until: Option<String>,
    #[serde(default)]
    authority_id: Option<String>,
    #[serde(default)]
    authority_version: Option<i64>,
}

/// Retained `z.coerce.number().int()` equivalent for the two coerced fields.
fn coerce_int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|v| i64::try_from(v).ok()))
            .or_else(|| {
                let f = number.as_f64()?;
                if f.fract() == 0.0 && f >= i64::MIN as f64 && f <= i64::MAX as f64 {
                    Some(f as i64)
                } else {
                    None
                }
            }),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn required_string(value: Option<&String>) -> Result<String, BusinessError> {
    value
        .filter(|v| !v.is_empty())
        .cloned()
        .ok_or_else(|| invalid("Supply every required Legal governance field."))
}

fn positive(value: Option<i64>) -> Result<i64, BusinessError> {
    value
        .filter(|v| *v > 0)
        .ok_or_else(|| invalid("Use a current Legal governance version."))
}

fn valid_field_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    key.chars().count() <= 40 && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Parse and shape-check one governance command body against the retained
/// zod schemas. `expectedVersion` presence is enforced again during
/// execution, after replay, exactly as the retained staging order does.
pub fn parse_governance_command(raw: &Value) -> Result<GovernanceCommand, BusinessError> {
    let wire: GovernanceWire = serde_json::from_value(raw.clone())
        .map_err(|_| invalid("Use a current Legal governance action."))?;
    let action = GovernanceAction::parse(&wire.action)
        .ok_or_else(|| invalid("Use a current Legal governance action."))?;
    let reason = validate_reason(wire.reason.as_deref().unwrap_or_default())?;
    if let Some(expected) = wire.expected_version
        && expected <= 0 {
            return Err(invalid("Use a current Legal governance version."));
        }
    let mut command = GovernanceCommand {
        action,
        id: wire.id.clone(),
        expected_version: wire.expected_version,
        reason,
        name: wire.name.clone(),
        sla_days: None,
        fields: None,
        form_id: wire.form_id.clone(),
        form_version: wire.form_version,
        answers: wire.answers.clone(),
        escalation_owner: wire.escalation_owner.clone(),
        user_id: wire.user_id.clone(),
        document_id: wire.document_id.clone(),
        currency: wire.currency.clone(),
        limit_minor: None,
        valid_from: wire.valid_from.clone(),
        valid_until: wire.valid_until.clone(),
        authority_id: wire.authority_id.clone(),
        authority_version: wire.authority_version,
    };
    match action {
        GovernanceAction::FormCreate => {
            let name = wire.name.clone().unwrap_or_default();
            if !(3..=200).contains(&name.chars().count()) {
                return Err(invalid("Name the intake form in 3 to 200 characters."));
            }
            let sla_days = wire
                .sla_days
                .as_ref()
                .and_then(coerce_int)
                .filter(|v| (1..=365).contains(v))
                .ok_or_else(|| invalid("Choose an intake SLA from 1 to 365 days."))?;
            let fields = wire
                .fields
                .clone()
                .filter(|f| (1..=30).contains(&f.len()))
                .ok_or_else(|| invalid("Define 1 to 30 intake form fields."))?;
            let mut seen = BTreeSet::new();
            for f in &fields {
                if !valid_field_key(&f.key)
                    || !(1..=200).contains(&f.label.chars().count())
                    || !["text", "date", "number"].contains(&f.field_type.as_str())
                    || !seen.insert(f.key.clone())
                {
                    return Err(invalid("Define valid unique intake form fields."));
                }
            }
            command.sla_days = Some(sla_days);
            command.fields = Some(fields);
        }
        GovernanceAction::FormApprove => {
            required_string(wire.form_id.as_ref())?;
            positive(wire.form_version)?;
        }
        GovernanceAction::IntakeApply => {
            required_string(wire.form_id.as_ref())?;
            let answers = wire
                .answers
                .as_ref()
                .ok_or_else(|| invalid("Supply the intake answers."))?;
            if answers.values().any(|v| v.chars().count() > 12000) {
                return Err(invalid("Use smaller intake answers."));
            }
        }
        GovernanceAction::AuthorityCreate => {
            required_string(wire.user_id.as_ref())?;
            required_string(wire.document_id.as_ref())?;
            let currency = wire.currency.as_deref().unwrap_or_default();
            if currency.chars().count() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
                return Err(invalid("Use a three-letter currency code."));
            }
            let limit_minor = wire
                .limit_minor
                .as_ref()
                .and_then(coerce_int)
                .filter(|v| (0..=9007199254740991).contains(v))
                .ok_or_else(|| invalid("Use a valid authority limit."))?;
            for date in [wire.valid_from.as_deref(), wire.valid_until.as_deref()] {
                if !date.is_some_and(valid_calendar_date) {
                    return Err(invalid("Use valid calendar dates."));
                }
            }
            command.limit_minor = Some(limit_minor);
        }
        GovernanceAction::AuthorityApprove | GovernanceAction::AuthorityRevoke => {
            required_string(wire.authority_id.as_ref())?;
            positive(wire.authority_version)?;
        }
    }
    if !action.is_form()
        && wire
            .id
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
        {
            return Err(invalid("Choose the current Legal record."));
        }
    Ok(command)
}

fn valid_number_answer(answer: &str) -> bool {
    let mut parts = answer.splitn(2, '.');
    let int_part = parts.next().unwrap_or_default();
    if int_part.is_empty() || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(frac) => {
            !frac.is_empty() && frac.bytes().all(|b| b.is_ascii_digit()) && !frac.contains('.')
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
struct StoredIntakeField {
    key: String,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    #[serde(rename = "type")]
    field_type: String,
}

/// Execute one governance command. `request_hash` is the exact body hash
/// used by the retained receipt, so a lost response replays the result.
#[allow(clippy::too_many_arguments)]
pub async fn execute_governance_command<P: LegalGovernancePorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    identifiers: &mut impl IdentifierSource,
    now: i64,
) -> Result<Value, GovernanceError> {
    let command = parse_governance_command(raw)?;
    let operation = command.action.operation();
    if !actor.can(command.action.permission()) {
        return Err(
            forbidden("Your selected role cannot run this Legal governance command.").into(),
        );
    }
    if !actor.can(crate::domain::auxiliary::READ_PERMISSION) {
        return Err(forbidden("Your selected role cannot read Legal records.").into());
    }
    let item_id = command.id.as_deref().unwrap_or_default().to_owned();
    let item = if command.action.is_form() {
        None
    } else {
        let Some(item) = ports.item(actor, &item_id).await? else {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "LEGAL_NOT_FOUND",
                "Legal record is unavailable in your current scope.",
            )
            .into());
        };
        Some(item)
    };
    let aggregate = if item.is_some() {
        item_id.clone()
    } else {
        actor.company_id.as_str().to_owned()
    };
    if let Some(prior) = ports
        .replay(actor, key, request_hash, operation, &aggregate, raw)
        .await?
    {
        return Ok(prior);
    }
    let expected = if item.is_some() {
        let expected = positive_version(command.expected_version)?;
        ports
            .guard_changes(
                actor,
                &item_id,
                expected,
                command.action != GovernanceAction::AuthorityApprove,
            )
            .await?;
        Some(expected)
    } else {
        ports.company_lock(actor).await?;
        None
    };
    if command.action.is_form() && !actor.company_scoped() {
        return Err(legal_invalid("Manage intake forms at Company scope.").into());
    }
    match command.action {
        GovernanceAction::FormCreate => {
            let fields_json = serde_json::to_string(command.fields.as_deref().unwrap_or(&[]))
                .map_err(|_| invalid("Define valid unique intake form fields."))?;
            ports
                .create_form(
                    actor,
                    key.as_str(),
                    command.name.as_deref().unwrap_or_default(),
                    &fields_json,
                    command.sla_days.unwrap_or_default(),
                )
                .await?;
        }
        GovernanceAction::FormApprove => {
            let form_id = command.form_id.as_deref().unwrap_or_default();
            let form_version = command.form_version.unwrap_or_default();
            let Some(row) = ports.form_row(actor, form_id).await? else {
                return Err(legal_invalid("Form changed.").into());
            };
            if row.state != "draft" || row.version != form_version {
                return Err(legal_invalid("Form changed.").into());
            }
            if ports.same_person(actor, &row.created_by).await? {
                return Err(legal_invalid("An independent manager must approve this form.").into());
            }
            ports.approve_form(actor, form_id, form_version).await?;
        }
        GovernanceAction::IntakeApply => {
            let item = item.as_ref().expect("checked above");
            if item.kind != "request"
                || !["draft", "submitted", "triage"].contains(&item.state.as_str())
            {
                return Err(legal_invalid(
                    "Apply an intake form while the request is being prepared.",
                )
                .into());
            }
            let form_id = command.form_id.as_deref().unwrap_or_default();
            let Some(approved) = ports.approved_form(actor, form_id).await? else {
                return Err(legal_invalid("Choose an approved form.").into());
            };
            let fields: Vec<StoredIntakeField> = serde_json::from_str(&approved.fields)
                .map_err(|_| legal_invalid("Choose an approved form."))?;
            let answers = command.answers.as_ref().expect("checked in parse");
            if answers.keys().any(|k| !fields.iter().any(|f| &f.key == k)) {
                return Err(legal_invalid("Unknown intake field.").into());
            }
            for field in &fields {
                let answer = answers.get(&field.key).map(String::as_str).unwrap_or("");
                if field.required && answer.trim().is_empty() {
                    return Err(legal_invalid("Complete the required intake fields.").into());
                }
                if !answer.is_empty() && field.field_type == "date" && !valid_calendar_date(answer)
                {
                    return Err(legal_invalid("Use a valid calendar date.").into());
                }
                if !answer.is_empty()
                    && field.field_type == "number"
                    && !valid_number_answer(answer)
                {
                    return Err(legal_invalid("Use a valid number for the intake field.").into());
                }
            }
            if let Some(owner) = &command.escalation_owner
                && !ports.escalation_member(&item_id, owner).await? {
                    return Err(legal_invalid("Escalation owner needs explicit access.").into());
                }
            let answers_json = serde_json::to_string(answers)
                .map_err(|_| invalid("Supply the intake answers."))?;
            ports
                .apply_intake(
                    form_id,
                    &answers_json,
                    approved.sla_days,
                    command.escalation_owner.as_deref(),
                    &item_id,
                    now,
                )
                .await?;
        }
        GovernanceAction::AuthorityCreate => {
            let item = item.as_ref().expect("checked above");
            if !["contract", "corporate"].contains(&item.kind.as_str()) {
                return Err(
                    legal_invalid("Record authority on a contract or corporate record.").into(),
                );
            }
            let valid_from = command.valid_from.as_deref().unwrap_or_default();
            let valid_until = command.valid_until.as_deref().unwrap_or_default();
            if valid_until < valid_from {
                return Err(legal_invalid("Authority validity is reversed.").into());
            }
            let user_id = command.user_id.as_deref().unwrap_or_default();
            let document_id = command.document_id.as_deref().unwrap_or_default();
            if !ports.authority_document(document_id, &item_id).await? {
                return Err(
                    legal_invalid("Attach the authority evidence to this record first.").into(),
                );
            }
            if !ports.signer_access(&item_id, user_id, now).await? {
                return Err(legal_invalid("The signer needs explicit access.").into());
            }
            ports
                .create_authority(
                    actor,
                    key.as_str(),
                    &item_id,
                    user_id,
                    document_id,
                    command.currency.as_deref().unwrap_or_default(),
                    command.limit_minor.unwrap_or_default(),
                    valid_from,
                    valid_until,
                )
                .await?;
        }
        GovernanceAction::AuthorityApprove | GovernanceAction::AuthorityRevoke => {
            let authority_id = command.authority_id.as_deref().unwrap_or_default();
            let authority_version = command.authority_version.unwrap_or_default();
            let Some(row) = ports.authority_row(authority_id, &item_id).await? else {
                return Err(legal_invalid("Authority changed.").into());
            };
            if row.version != authority_version {
                return Err(legal_invalid("Authority changed.").into());
            }
            let approve = command.action == GovernanceAction::AuthorityApprove;
            let same_person = if approve && row.state == "proposed" {
                ports.same_person(actor, &row.created_by).await?
            } else {
                false
            };
            if approve && (row.state != "proposed" || same_person) {
                return Err(legal_invalid(
                    "An independent reviewer must approve the proposed authority.",
                )
                .into());
            }
            ports
                .decide_authority(
                    if approve { "approved" } else { "revoked" },
                    if approve {
                        Some(actor.user_id.as_str())
                    } else {
                        None
                    },
                    authority_id,
                    authority_version,
                )
                .await?;
        }
    }
    let version = item.as_ref().map_or(1, |i| i.version + 1);
    let result = json!({"id": aggregate, "version": version});
    let event_id = if item.is_some() {
        identifiers.next().as_str().to_owned()
    } else {
        String::new()
    };
    ports
        .commit(
            actor,
            key,
            request_hash,
            operation,
            &aggregate,
            version,
            expected,
            item.as_ref().map(|_| item_id.as_str()),
            event_id.as_str(),
            &command.reason,
            result,
            now,
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };
    use std::collections::VecDeque;

    fn actor(permissions: &[&str]) -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user-one").unwrap(),
            assignment_id: AssignmentId::new("assignment-one").unwrap(),
            holding_id: HoldingId::new("holding-one").unwrap(),
            company_id: CompanyId::new("company-one").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    struct Ids(VecDeque<&'static str>);
    impl IdentifierSource for Ids {
        fn next(&mut self) -> RecordId {
            RecordId::new(self.0.pop_front().unwrap_or("event-fallback")).unwrap()
        }
    }

    #[derive(Default)]
    struct Fake {
        replay: Option<Value>,
        replay_owner: Option<(String, String, String)>,
        seen_replay: Option<(String, String, String, String, String)>,
        committed_op: Option<(String, String)>,
        committed_event: Option<String>,
        item: Option<GovernanceItemRow>,
        form: Option<GovernanceFormRow>,
        approved: Option<GovernanceApprovedForm>,
        authority: Option<GovernanceAuthorityRow>,
        same_person_alt: Option<String>,
        member: bool,
        document: bool,
        signer: bool,
        committed: Option<Value>,
        created_form: bool,
        applied: bool,
    }

    macro_rules! ok {
        ($value:expr) => {
            Box::pin(async move { Ok($value) })
        };
    }

    impl LegalGovernancePorts for Fake {
        fn replay<'a>(
            &'a mut self,
            actor: &'a LegalAuxiliaryActor,
            _k: &'a CommandKey,
            _h: &'a str,
            operation: &'a str,
            aggregate: &'a str,
            _r: &'a Value,
        ) -> GovernanceFuture<'a, Option<Value>> {
            let owner = (
                actor.company_id.as_str().to_owned(),
                actor.user_id.as_str().to_owned(),
                actor.assignment_id.as_str().to_owned(),
            );
            self.seen_replay = Some((
                owner.0.clone(),
                owner.1.clone(),
                owner.2.clone(),
                operation.to_owned(),
                aggregate.to_owned(),
            ));
            if self.replay_owner.as_ref() == Some(&owner) {
                ok!(self.replay.clone())
            } else if self.replay_owner.is_some() {
                ok!(None)
            } else {
                ok!(self.replay.clone())
            }
        }
        fn item<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _i: &'a str,
        ) -> GovernanceFuture<'a, Option<GovernanceItemRow>> {
            ok!(self.item.clone())
        }
        fn same_person<'a>(
            &'a mut self,
            actor: &'a LegalAuxiliaryActor,
            user_id: &'a str,
        ) -> GovernanceFuture<'a, bool> {
            let same = actor.user_id.as_str() == user_id
                || self.same_person_alt.as_deref() == Some(user_id);
            Box::pin(async move { Ok(same) })
        }
        fn company_lock<'a>(&'a mut self, _a: &'a LegalAuxiliaryActor) -> GovernanceFuture<'a, ()> {
            ok!(())
        }
        fn guard_changes<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _i: &'a str,
            _v: i64,
            _e: bool,
        ) -> GovernanceFuture<'a, ()> {
            ok!(())
        }
        fn create_form<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _k: &'a str,
            _n: &'a str,
            _f: &'a str,
            _s: i64,
        ) -> GovernanceFuture<'a, ()> {
            self.created_form = true;
            ok!(())
        }
        fn form_row<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _f: &'a str,
        ) -> GovernanceFuture<'a, Option<GovernanceFormRow>> {
            ok!(self.form.clone())
        }
        fn approve_form<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _f: &'a str,
            _v: i64,
        ) -> GovernanceFuture<'a, ()> {
            ok!(())
        }
        fn approved_form<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _f: &'a str,
        ) -> GovernanceFuture<'a, Option<GovernanceApprovedForm>> {
            ok!(self.approved.clone())
        }
        fn escalation_member<'a>(
            &'a mut self,
            _i: &'a str,
            _u: &'a str,
        ) -> GovernanceFuture<'a, bool> {
            ok!(self.member)
        }
        fn apply_intake<'a>(
            &'a mut self,
            _f: &'a str,
            _a: &'a str,
            _s: i64,
            _e: Option<&'a str>,
            _i: &'a str,
            _n: i64,
        ) -> GovernanceFuture<'a, ()> {
            self.applied = true;
            ok!(())
        }
        fn authority_document<'a>(
            &'a mut self,
            _d: &'a str,
            _i: &'a str,
        ) -> GovernanceFuture<'a, bool> {
            ok!(self.document)
        }
        fn signer_access<'a>(
            &'a mut self,
            _i: &'a str,
            _u: &'a str,
            _n: i64,
        ) -> GovernanceFuture<'a, bool> {
            ok!(self.signer)
        }
        fn create_authority<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _k: &'a str,
            _i: &'a str,
            _u: &'a str,
            _d: &'a str,
            _c: &'a str,
            _l: i64,
            _f: &'a str,
            _t: &'a str,
        ) -> GovernanceFuture<'a, ()> {
            ok!(())
        }
        fn authority_row<'a>(
            &'a mut self,
            _a: &'a str,
            _i: &'a str,
        ) -> GovernanceFuture<'a, Option<GovernanceAuthorityRow>> {
            ok!(self.authority.clone())
        }
        fn decide_authority<'a>(
            &'a mut self,
            _s: &'a str,
            _a: Option<&'a str>,
            _i: &'a str,
            _v: i64,
        ) -> GovernanceFuture<'a, ()> {
            ok!(())
        }
        #[allow(clippy::too_many_arguments)]
        fn commit<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _k: &'a CommandKey,
            _h: &'a str,
            operation: &'a str,
            aggregate: &'a str,
            _v: i64,
            _e: Option<i64>,
            _i: Option<&'a str>,
            event_id: &'a str,
            _n: &'a str,
            result: Value,
            _now: i64,
        ) -> GovernanceFuture<'a, Value> {
            self.committed_op = Some((operation.to_owned(), aggregate.to_owned()));
            self.committed_event = Some(event_id.to_owned());
            self.committed = Some(result.clone());
            ok!(result)
        }
    }

    fn run(
        fake: &mut Fake,
        actor: &LegalAuxiliaryActor,
        raw: Value,
    ) -> Result<Value, BusinessError> {
        let key = CommandKey::new("command-key-one").unwrap();
        let mut ids = Ids(VecDeque::from(["event-one", "event-two"]));
        let result = futures_block_on(execute_governance_command(
            fake,
            actor,
            &key,
            "hash",
            &raw,
            &mut ids,
            1_767_225_600_000,
        ));
        match result {
            Ok(value) => Ok(value),
            Err(PgTransactionError::Business(error)) => Err(error),
            Err(PgTransactionError::Persistence(error)) => {
                panic!("unexpected persistence error: {error:?}")
            }
        }
    }

    // Minimal block-on for sync tests over the boxed-future ports.
    fn futures_block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::sync::Arc;
        use std::task::{Context, Poll, Wake};
        struct Nop;
        impl Wake for Nop {
            fn wake(self: Arc<Self>) {}
        }
        let waker = Arc::new(Nop).into();
        let mut cx = Context::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn form_create_commits_company_result() {
        let mut fake = Fake::default();
        let raw = json!({
            "action":"form.create","reason":"Onboard vendor requests",
            "name":"Vendor intake","slaDays":5,
            "fields":[{"key":"vendor","label":"Vendor","required":true,"type":"text"}]
        });
        let out = run(&mut fake, &actor(&["legal.manage", "legal.read"]), raw).unwrap();
        assert!(fake.created_form);
        assert_eq!(out["id"], "company-one");
        assert_eq!(out["version"], 1);
    }

    #[test]
    fn form_create_rejects_duplicate_field_keys_and_branch_scope() {
        let raw = json!({
            "action":"form.create","reason":"Onboard vendor requests",
            "name":"Vendor intake","slaDays":5,
            "fields":[
                {"key":"vendor","label":"Vendor","required":true,"type":"text"},
                {"key":"vendor","label":"Again","required":false,"type":"text"}
            ]
        });
        assert!(parse_governance_command(&raw).is_err());
        let mut scoped = actor(&["legal.manage", "legal.read"]);
        scoped.branch_id = Some(RecordId::new("branch-one").unwrap());
        let mut fake = Fake::default();
        let raw = json!({
            "action":"form.create","reason":"Onboard vendor requests",
            "name":"Vendor intake","slaDays":5,
            "fields":[{"key":"vendor","label":"Vendor","required":true,"type":"text"}]
        });
        assert!(run(&mut fake, &scoped, raw).is_err());
    }

    #[test]
    fn form_approve_requires_an_independent_manager() {
        let raw = json!({
            "action":"form.approve","reason":"Review complete",
            "formId":"form-one","formVersion":1
        });
        let mut fake = Fake::default();
        fake.form = Some(GovernanceFormRow {
            created_by: "user-one".into(),
            state: "draft".into(),
            version: 1,
        });
        let err = run(&mut fake, &actor(&["legal.manage", "legal.read"]), raw).unwrap_err();
        assert_eq!(err.code, "LEGAL_INVALID");
        fake.form = Some(GovernanceFormRow {
            created_by: "manager-two".into(),
            state: "draft".into(),
            version: 1,
        });
        let raw = json!({
            "action":"form.approve","reason":"Review complete",
            "formId":"form-one","formVersion":1
        });
        assert!(run(&mut fake, &actor(&["legal.manage", "legal.read"]), raw).is_ok());
    }

    #[test]
    fn form_approve_rejects_same_person_under_an_alternate_user_id() {
        let mut fake = Fake {
            form: Some(GovernanceFormRow {
                created_by: "user-alt".into(),
                state: "draft".into(),
                version: 1,
            }),
            same_person_alt: Some("user-alt".into()),
            ..Fake::default()
        };
        let raw = json!({
            "action":"form.approve","reason":"Review complete",
            "formId":"form-one","formVersion":1
        });
        let err = run(&mut fake, &actor(&["legal.manage", "legal.read"]), raw).unwrap_err();
        assert_eq!(err.code, "LEGAL_INVALID");
        assert!(fake.committed.is_none());
    }

    #[test]
    fn authority_approve_rejects_same_person_under_an_alternate_user_id() {
        let mut fake = Fake {
            item: Some(GovernanceItemRow {
                kind: "contract".into(),
                state: "approval".into(),
                version: 2,
            }),
            authority: Some(GovernanceAuthorityRow {
                created_by: "user-alt".into(),
                state: "proposed".into(),
                version: 1,
            }),
            same_person_alt: Some("user-alt".into()),
            ..Fake::default()
        };
        let raw = json!({
            "action":"authority.approve","id":"item-one","expectedVersion":2,
            "reason":"Review complete","authorityId":"authority-one","authorityVersion":1
        });
        let err = run(&mut fake, &actor(&["legal.approve", "legal.read"]), raw).unwrap_err();
        assert_eq!(err.code, "LEGAL_INVALID");
        assert!(fake.committed.is_none());
    }

    #[test]
    fn intake_apply_validates_answers() {
        let mut fake = Fake {
            item: Some(GovernanceItemRow {
                kind: "request".into(),
                state: "draft".into(),
                version: 3,
            }),
            approved: Some(GovernanceApprovedForm {
                fields: r#"[{"key":"vendor","label":"Vendor","required":true,"type":"text"},{"key":"due","label":"Due","required":false,"type":"date"}]"#
                    .into(),
                sla_days: 7,
            }),
            ..Fake::default()
        };
        let raw = json!({
            "action":"intake.apply","id":"item-one","expectedVersion":3,
            "reason":"Apply vendor intake","formId":"form-one",
            "answers":{"vendor":"Acme","due":"2026-02-30"}
        });
        let err = run(&mut fake, &actor(&["legal.edit", "legal.read"]), raw).unwrap_err();
        assert_eq!(err.code, "LEGAL_INVALID");
        let raw = json!({
            "action":"intake.apply","id":"item-one","expectedVersion":3,
            "reason":"Apply vendor intake","formId":"form-one",
            "answers":{"vendor":"Acme","due":"2026-03-01"}
        });
        let out = run(&mut fake, &actor(&["legal.edit", "legal.read"]), raw).unwrap();
        assert!(fake.applied);
        assert_eq!(out["version"], 4);
    }

    #[test]
    fn authority_create_rejects_reversed_validity() {
        let mut fake = Fake {
            item: Some(GovernanceItemRow {
                kind: "contract".into(),
                state: "active".into(),
                version: 2,
            }),
            document: true,
            signer: true,
            ..Fake::default()
        };
        let raw = json!({
            "action":"authority.create","id":"item-one","expectedVersion":2,
            "reason":"Delegate signing limit","userId":"signer-one",
            "documentId":"doc-one","currency":"THB","limitMinor":1000,
            "validFrom":"2026-06-01","validUntil":"2026-01-01"
        });
        assert!(run(&mut fake, &actor(&["legal.edit", "legal.read"]), raw).is_err());
    }

    #[test]
    fn replay_short_circuits_before_guards() {
        let mut fake = Fake {
            replay: Some(json!({"id": "company-one", "version": 1})),
            item: Some(GovernanceItemRow {
                kind: "request".into(),
                state: "draft".into(),
                version: 3,
            }),
            ..Fake::default()
        };
        let raw = json!({
            "action":"intake.apply","id":"item-one","expectedVersion":3,
            "reason":"Apply vendor intake","formId":"form-one","answers":{}
        });
        let out = run(&mut fake, &actor(&["legal.edit", "legal.read"]), raw).unwrap();
        assert_eq!(out["version"], 1);
        assert!(!fake.applied);
        assert!(fake.committed.is_none());
    }

    #[test]
    fn replay_is_actor_scoped_and_retry_preserved() {
        let owner = actor(&["legal.edit", "legal.read"]);
        let prior = json!({"id": "item-one", "version": 3});
        let mut fake = Fake {
            replay: Some(prior.clone()),
            replay_owner: Some((
                owner.company_id.as_str().to_owned(),
                owner.user_id.as_str().to_owned(),
                owner.assignment_id.as_str().to_owned(),
            )),
            item: Some(GovernanceItemRow {
                kind: "request".into(),
                state: "draft".into(),
                version: 3,
            }),
            approved: Some(GovernanceApprovedForm {
                fields: r#"[{"key":"vendor","label":"Vendor","required":true,"type":"text"}]"#
                    .into(),
                sla_days: 7,
            }),
            ..Fake::default()
        };
        let raw = json!({
            "action":"intake.apply","id":"item-one","expectedVersion":3,
            "reason":"Apply vendor intake","formId":"form-one",
            "answers":{"vendor":"Acme"}
        });
        let out = run(&mut fake, &owner, raw.clone()).unwrap();
        assert_eq!(out, prior);
        assert!(!fake.applied);
        assert!(fake.committed.is_none());
        let seen = fake.seen_replay.clone().unwrap();
        assert_eq!(seen.0, "company-one");
        assert_eq!(seen.1, "user-one");
        assert_eq!(seen.2, "assignment-one");
        assert_eq!(seen.3, "intake.apply");
        assert_eq!(seen.4, "item-one");
        let mut foreign = actor(&["legal.edit", "legal.read"]);
        foreign.company_id = CompanyId::new("company-two").unwrap();
        let out = run(&mut fake, &foreign, raw).unwrap();
        assert_ne!(out, prior);
        assert_eq!(out["version"], 4);
        assert!(fake.applied);
        let seen = fake.seen_replay.clone().unwrap();
        assert_eq!(seen.0, "company-two");
        assert_eq!(seen.3, "intake.apply");
        assert_eq!(seen.4, "item-one");
        assert_eq!(
            fake.committed_op,
            Some(("intake.apply".to_owned(), "item-one".to_owned()))
        );
        assert_eq!(fake.committed_event.as_deref(), Some("event-one"));
    }

    #[test]
    fn replay_operation_and_aggregate_match_commit() {
        let mut fake = Fake {
            item: Some(GovernanceItemRow {
                kind: "request".into(),
                state: "draft".into(),
                version: 3,
            }),
            approved: Some(GovernanceApprovedForm {
                fields: r#"[{"key":"vendor","label":"Vendor","required":true,"type":"text"}]"#
                    .into(),
                sla_days: 7,
            }),
            ..Fake::default()
        };
        let raw = json!({
            "action":"intake.apply","id":"item-one","expectedVersion":3,
            "reason":"Apply vendor intake","formId":"form-one",
            "answers":{"vendor":"Acme"}
        });
        assert!(run(&mut fake, &actor(&["legal.edit", "legal.read"]), raw).is_ok());
        let seen = fake.seen_replay.clone().unwrap();
        assert_eq!(seen.3, "intake.apply");
        assert_eq!(seen.4, "item-one");
        assert_eq!(
            fake.committed_op,
            Some(("intake.apply".to_owned(), "item-one".to_owned()))
        );
        assert_eq!(fake.committed_event.as_deref(), Some("event-one"));
        assert_eq!(fake.committed, Some(json!({"id": "item-one", "version": 4})));
        let mut fake = Fake::default();
        let raw = json!({
            "action":"form.create","reason":"Onboard vendor requests",
            "name":"Vendor intake","slaDays":5,
            "fields":[{"key":"vendor","label":"Vendor","required":true,"type":"text"}]
        });
        assert!(run(&mut fake, &actor(&["legal.manage", "legal.read"]), raw).is_ok());
        let seen = fake.seen_replay.clone().unwrap();
        assert_eq!(seen.3, "form.create");
        assert_eq!(seen.4, "company-one");
        assert_eq!(
            fake.committed_op,
            Some(("form.create".to_owned(), "company-one".to_owned()))
        );
        assert_eq!(fake.committed_event.as_deref(), Some(""));
        assert_eq!(
            fake.committed,
            Some(json!({"id": "company-one", "version": 1}))
        );
    }
}
