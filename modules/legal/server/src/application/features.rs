//! Native Legal feature-workflow commands: create, update and transition
//! for the ten retained workflow categories.
//!
//! Faithful port of the retained application
//! (`modules/legal/server/src/application/features.ts`) over the native
//! auxiliary actor, with workflow rules from
//! `crate::domain::legal_features`. The owner unit stays in the adapter:
//! replay first, item guards re-checked, and receipt/audit/outbox/item
//! version/event/history written in the same serializable transaction.
use crate::domain::{
    auxiliary::{FEATURE_SPECS, LegalAuxiliaryActor},
    legal_features::{
        feature_next_states, feature_spec, legal_invalid, privacy_decision_error,
        valid_calendar_date, validate_feature_data,
    },
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, IdentifierSource,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin};

pub type FeaturesError = PgTransactionError<BusinessError>;
pub type FeaturesFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, FeaturesError>> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FeatureAction {
    Create,
    Update,
    Transition,
}

impl FeatureAction {
    pub fn parse(action: &str) -> Option<Self> {
        Some(match action {
            "feature.create" => Self::Create,
            "feature.update" => Self::Update,
            "feature.transition" => Self::Transition,
            _ => return None,
        })
    }

    pub fn operation(&self) -> &'static str {
        match self {
            Self::Create => "feature.create",
            Self::Update => "feature.update",
            Self::Transition => "feature.transition",
        }
    }
}

#[derive(Clone, Debug)]
pub struct FeatureItemRow {
    pub kind: String,
    pub version: i64,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub data: Value,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeatureRow {
    pub id: String,
    pub title: String,
    pub owner_id: String,
    pub due_date: Option<String>,
    pub state: String,
    pub version: i64,
    pub data: BTreeMap<String, String>,
    pub created_by: String,
    pub updated_by: String,
}

#[derive(Clone, Debug)]
pub struct FeatureCommand {
    pub action: FeatureAction,
    pub id: String,
    pub expected_version: i64,
    pub category: String,
    pub feature_id: Option<String>,
    pub feature_version: Option<i64>,
    pub state: Option<String>,
    pub reason: String,
    pub data: Option<BTreeMap<String, String>>,
}

/// One serializable Legal feature unit. Every method borrows the caller's
/// connection; none opens an independent transaction.
#[allow(clippy::too_many_arguments)]
pub trait LegalFeaturePorts {
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        raw: &'a Value,
    ) -> FeaturesFuture<'a, Option<Value>>;
    fn item<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> FeaturesFuture<'a, Option<FeatureItemRow>>;
    fn same_person<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        user_id: &'a str,
    ) -> FeaturesFuture<'a, bool> {
        Box::pin(async move { Ok(actor.user_id.as_str() == user_id) })
    }
    fn enabled<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor) -> FeaturesFuture<'a, bool>;
    fn editor<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
    ) -> FeaturesFuture<'a, bool>;
    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        expected_version: i64,
        edit: bool,
    ) -> FeaturesFuture<'a, ()>;
    /// `legal_person_eligible(company, user, branch, department, NULL)` over
    /// the item scope. Serves both the retained eligibility check and the
    /// staged person guard, which evaluate the same predicate.
    fn person_eligible<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        user_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> FeaturesFuture<'a, bool>;
    fn owner_membership<'a>(
        &'a mut self,
        item_id: &'a str,
        owner_id: &'a str,
    ) -> FeaturesFuture<'a, bool>;
    fn attached_document<'a>(
        &'a mut self,
        document_id: &'a str,
        item_id: &'a str,
    ) -> FeaturesFuture<'a, bool>;
    fn feature_row<'a>(
        &'a mut self,
        category: &'a str,
        feature_id: &'a str,
        item_id: &'a str,
    ) -> FeaturesFuture<'a, Option<FeatureRow>>;
    #[allow(clippy::too_many_arguments)]
    fn create_feature<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        category: &'a str,
        id: &'a str,
        item_id: &'a str,
        title: &'a str,
        owner_id: &'a str,
        due_date: Option<&'a str>,
        state: &'a str,
        data_json: &'a str,
        now: i64,
    ) -> FeaturesFuture<'a, ()>;
    fn conflict_cleared<'a>(&'a mut self, item_id: &'a str) -> FeaturesFuture<'a, bool>;
    fn approved_fees<'a>(
        &'a mut self,
        item_id: &'a str,
        exclude_feature_id: &'a str,
    ) -> FeaturesFuture<'a, i64>;
    #[allow(clippy::too_many_arguments)]
    fn update_feature<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        category: &'a str,
        id: &'a str,
        version: i64,
        state: &'a str,
        data_json: &'a str,
        now: i64,
    ) -> FeaturesFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn record_feature_history<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        identifier: &'a str,
        item_id: &'a str,
        feature_id: &'a str,
        category: &'a str,
        version: i64,
        snapshot_json: &'a str,
        reason: &'a str,
        now: i64,
    ) -> FeaturesFuture<'a, ()>;
    /// Writes receipt, audit, outbox, the item version advance
    /// (compare-and-swap) and the lifecycle event in the caller's unit.
    #[allow(clippy::too_many_arguments)]
    fn commit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        version: i64,
        expected_version: i64,
        event_id: &'a str,
        note: &'a str,
        result: Value,
        now: i64,
    ) -> FeaturesFuture<'a, Value>;
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("LEGAL_REQUEST_INVALID", message)
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeatureWire {
    action: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    expected_version: Option<i64>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    feature_id: Option<String>,
    #[serde(default)]
    feature_version: Option<i64>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    data: Option<BTreeMap<String, String>>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    owner_id: Option<String>,
    #[serde(default)]
    due_date: Option<Value>,
}

/// Parse the retained base feature-command schema.
pub fn parse_feature_command(raw: &Value) -> Result<FeatureCommand, BusinessError> {
    let wire: FeatureWire = serde_json::from_value(raw.clone())
        .map_err(|_| invalid("Use a current Legal feature action."))?;
    let action = FeatureAction::parse(&wire.action)
        .ok_or_else(|| invalid("Use a current Legal feature action."))?;
    let id = wire
        .id
        .filter(|v| !v.is_empty())
        .ok_or_else(|| invalid("Choose the current Legal record."))?;
    let expected_version = wire
        .expected_version
        .filter(|v| *v > 0)
        .ok_or_else(|| invalid("Use a current Legal record version."))?;
    let category = wire
        .category
        .filter(|v| feature_spec(v).is_some())
        .ok_or_else(|| invalid("Choose a current Legal feature category."))?;
    if let Some(version) = wire.feature_version
        && version <= 0 {
            return Err(invalid("Use a current workflow version."));
        }
    let reason = wire.reason.clone().unwrap_or_default();
    if reason.encode_utf16().count() > 4000 {
        return Err(invalid("Explain the decision in at most 4,000 characters."));
    }
    if let Some(data) = &wire.data
        && data.values().any(|v| v.encode_utf16().count() > 12000) {
            return Err(invalid("Use smaller workflow fields."));
        }
    Ok(FeatureCommand {
        action,
        id,
        expected_version,
        category,
        feature_id: wire.feature_id,
        feature_version: wire.feature_version,
        state: wire.state,
        reason,
        data: wire.data,
    })
}

/// Retained `parseFeature` input shape plus domain data validation for the
/// create path. Returns `(title, owner_id, due_date, data)`.
struct FeatureInput {
    title: String,
    owner_id: String,
    due_date: Option<String>,
    data: BTreeMap<String, String>,
}

fn parse_feature_input(
    raw: &Value,
    category: &str,
    now: i64,
) -> Result<FeatureInput, BusinessError> {
    let wire: FeatureWire = serde_json::from_value(raw.clone())
        .map_err(|_| invalid("Use a current Legal feature action."))?;
    let title = wire.title.unwrap_or_default();
    let trimmed = title.trim();
    if !(3..=200).contains(&trimmed.encode_utf16().count()) {
        return Err(legal_invalid("Name the workflow in 3 to 200 characters."));
    }
    let owner_id = wire
        .owner_id
        .filter(|v| !v.is_empty())
        .ok_or_else(|| legal_invalid("Choose the workflow owner."))?;
    let due_date = match &wire.due_date {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if valid_calendar_date(text) => Some(text.clone()),
        Some(_) => return Err(legal_invalid("Use a valid calendar date.")),
    };
    let data = wire
        .data
        .ok_or_else(|| legal_invalid("Complete the workflow fields."))?;
    validate_feature_data(category, &data, now)?;
    Ok(FeatureInput {
        title: trimmed.to_owned(),
        owner_id,
        due_date,
        data,
    })
}

/// Retained `parseFeature` re-validation of merged update data: the stored
/// title/owner/due date are carried back through the same input schema.
fn validate_merged_feature(
    category: &str,
    row: &FeatureRow,
    data: &BTreeMap<String, String>,
    now: i64,
) -> Result<(), BusinessError> {
    let title = row.title.trim();
    if !(3..=200).contains(&title.encode_utf16().count()) || row.owner_id.is_empty() {
        return Err(legal_invalid("Name the workflow in 3 to 200 characters."));
    }
    if let Some(due) = &row.due_date
        && !valid_calendar_date(due) {
            return Err(legal_invalid("Use a valid calendar date."));
        }
    validate_feature_data(category, data, now)
}

const EDITABLE_STATES: [&str; 11] = [
    "draft",
    "planned",
    "preparing",
    "open",
    "remediation",
    "in_progress",
    "received",
    "awaiting_information",
    "assessed",
    "requested",
    "pending",
];

fn data_text<'a>(data: &'a BTreeMap<String, String>, key: &str) -> &'a str {
    data.get(key).map(String::as_str).unwrap_or_default()
}

/// Exact integer parsing for retained `BigInt(...)` budget arithmetic.
/// Non-integral budget values fail closed.
fn budget_amount(item_data: &Value) -> Result<i128, BusinessError> {
    let raw = item_data.get("budget").cloned().unwrap_or(Value::Null);
    let text = match &raw {
        Value::Null => "0".to_owned(),
        Value::String(s) if s.is_empty() => "0".to_owned(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return Err(legal_invalid("Use a valid counsel budget.")),
    };
    text.trim()
        .parse::<i128>()
        .map_err(|_| legal_invalid("Use a valid counsel budget."))
}

struct FeatureSnapshot<'a> {
    id: &'a str,
    item_id: &'a str,
    category: &'a str,
    title: &'a str,
    owner_id: &'a str,
    due_date: Option<&'a str>,
    state: &'a str,
    version: i64,
    data: &'a BTreeMap<String, String>,
    created_by: &'a str,
    updated_by: &'a str,
    updated_at: i64,
}

fn snapshot_json(req: FeatureSnapshot<'_>) -> String {
    let FeatureSnapshot {
        id,
        item_id,
        category,
        title,
        owner_id,
        due_date,
        state,
        version,
        data,
        created_by,
        updated_by,
        updated_at,
    } = req;
    json!({
        "id": id,
        "item_id": item_id,
        "category": category,
        "title": title,
        "owner_id": owner_id,
        "due_date": due_date,
        "state": state,
        "version": version,
        "data": data,
        "created_by": created_by,
        "updated_by": updated_by,
        "updated_at": updated_at,
    })
    .to_string()
}

/// Execute one feature command in retained order: read access, requester
/// scope, replay, register membership, owner-response scoping, edit access,
/// guards, then the create/update/transition branch and commit.
#[allow(clippy::too_many_arguments)]
pub async fn execute_feature_command<P: LegalFeaturePorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    identifiers: &mut impl IdentifierSource,
    now: i64,
) -> Result<Value, FeaturesError> {
    let command = parse_feature_command(raw)?;
    let operation = command.action.operation();
    let spec = feature_spec(&command.category).expect("checked in parse");
    if !actor.can(crate::domain::auxiliary::READ_PERMISSION) {
        return Err(forbidden(
            "PERMISSION_REQUIRED",
            "Your selected role cannot read Legal records.",
        )
        .into());
    }
    let Some(item) = ports.item(actor, &command.id).await? else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "LEGAL_NOT_FOUND",
            "Legal record is unavailable in your current scope.",
        )
        .into());
    };
    if actor.is_requester() {
        return Err(forbidden(
            "LEGAL_REQUESTER_SCOPE",
            "Reply to the Legal team through the request discussion.",
        )
        .into());
    }
    if let Some(prior) = ports
        .replay(actor, key, request_hash, operation, &command.id, raw)
        .await?
    {
        return Ok(prior);
    }
    let kinds = FEATURE_SPECS
        .iter()
        .find(|(name, _, _)| *name == command.category)
        .map(|(_, _, kinds)| *kinds)
        .unwrap_or(&[]);
    if !kinds.contains(&item.kind.as_str()) {
        return Err(legal_invalid("This workflow does not belong to this register.").into());
    }
    let row = match command.feature_id.as_deref() {
        Some(feature_id) => {
            ports
                .feature_row(&command.category, feature_id, &command.id)
                .await?
        }
        None => None,
    };
    let owner_response = row.is_some()
        && command.action != FeatureAction::Create
        && ["intake", "policy_ack"].contains(&command.category.as_str())
        && match row.as_ref() {
            Some(r) => ports.same_person(actor, &r.owner_id).await?,
            None => false,
        };
    if !owner_response {
        if !actor.can("legal.edit") {
            return Err(forbidden(
                "PERMISSION_REQUIRED",
                "Your selected role cannot edit Legal records.",
            )
            .into());
        }
        if !ports.enabled(actor).await? {
            return Err(conflict(
                "LEGAL_DISABLED",
                "Legal is read-only until enabled for this Company.",
            )
            .into());
        }
        if !ports.editor(actor, &command.id).await? {
            return Err(
                forbidden("LEGAL_EDITOR_REQUIRED", "An editor membership is required.").into(),
            );
        }
    }
    ports
        .guard_changes(
            actor,
            &command.id,
            command.expected_version,
            !owner_response,
        )
        .await?;

    let (snapshot_id, snapshot_title, snapshot_state, snapshot_version, snapshot);
    if command.action == FeatureAction::Create {
        let FeatureInput {
            title,
            owner_id,
            due_date,
            data,
        } = parse_feature_input(raw, &command.category, now)?;
        let branch = item.branch_id.as_deref();
        let department = item.department_id.as_deref();
        if !ports
            .person_eligible(actor, &owner_id, branch, department)
            .await?
        {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "LEGAL_PERSON_UNAVAILABLE",
                "Choose an active person with access to this Company and record scope.",
            )
            .into());
        }
        if !ports
            .person_eligible(actor, &owner_id, branch, department)
            .await?
        {
            return Err(conflict(
                "LEGAL_GUARD_FAILED",
                "The workflow owner is not eligible for this record.",
            )
            .into());
        }
        if !ports.owner_membership(&command.id, &owner_id).await? {
            return Err(
                legal_invalid("Grant explicit record access to the workflow owner first.").into(),
            );
        }
        if ["custody", "policy_ack"].contains(&command.category.as_str())
            && !ports
                .attached_document(data_text(&data, "documentId"), &command.id)
                .await?
        {
            return Err(
                legal_invalid("Choose an immutable document version on this record.").into(),
            );
        }
        let id = identifiers.next().as_str().to_owned();
        let data_json = serde_json::to_string(&data)
            .map_err(|_| legal_invalid("Complete the workflow fields."))?;
        ports
            .create_feature(
                actor,
                &command.category,
                &id,
                &command.id,
                &title,
                &owner_id,
                due_date.as_deref(),
                spec.initial,
                &data_json,
                now,
            )
            .await?;
        snapshot = snapshot_json(FeatureSnapshot {
            id: &id,
            item_id: &command.id,
            category: &command.category,
            title: &title,
            owner_id: &owner_id,
            due_date: due_date.as_deref(),
            state: spec.initial,
            version: 1,
            data: &data,
            created_by: actor.user_id.as_str(),
            updated_by: actor.user_id.as_str(),
            updated_at: now,
        });
        snapshot_id = id;
        snapshot_title = title;
        snapshot_state = spec.initial.to_owned();
        snapshot_version = 1;
    } else {
        let Some(row) = row else {
            return Err(conflict(
                "LEGAL_VERSION_CONFLICT",
                "Workflow changed. Refresh before saving.",
            )
            .into());
        };
        if Some(row.version) != command.feature_version {
            return Err(conflict(
                "LEGAL_VERSION_CONFLICT",
                "Workflow changed. Refresh before saving.",
            )
            .into());
        }
        let mut data = row.data.clone();
        if let Some(provided) = &command.data {
            for (key, value) in provided {
                data.insert(key.clone(), value.clone());
            }
        }
        validate_merged_feature(&command.category, &row, &data, now)?;
        if owner_response
            && let Some(provided) = &command.data
                && provided.iter().any(|(k, v)| {
                    !["response", "evidence"].contains(&k.as_str()) && row.data.get(k) != Some(v)
                }) {
                    return Err(legal_invalid(
                        "Only the response and acknowledgement may be changed.",
                    )
                    .into());
                }
        if command.action == FeatureAction::Update && !EDITABLE_STATES.contains(&row.state.as_str())
        {
            return Err(
                legal_invalid("Return this workflow for changes before editing it.").into(),
            );
        }
        let state = if command.action == FeatureAction::Transition {
            let target = command
                .state
                .clone()
                .ok_or_else(|| legal_invalid("Choose the next workflow state."))?;
            if !feature_next_states(spec, &row.state).contains(&target.as_str()) {
                return Err(conflict(
                    "LEGAL_TRANSITION",
                    "This workflow transition is unavailable.",
                )
                .into());
            }
            if spec.evidence_states.contains(&target.as_str())
                && data_text(&data, "evidence").trim().is_empty()
            {
                return Err(legal_invalid("Evidence is required for this decision.").into());
            }
            if command.category == "intake"
                && target == "responded"
                && data_text(&data, "response").trim().is_empty()
            {
                return Err(legal_invalid("A response is required.").into());
            }
            if command.category == "policy_ack"
                && !ports.same_person(actor, &row.owner_id).await?
            {
                return Err(legal_invalid(
                    "Only the assigned recipient can acknowledge this policy.",
                )
                .into());
            }
            if spec.independent_states.contains(&target.as_str()) {
                if !actor.can("legal.approve") {
                    return Err(forbidden(
                        "PERMISSION_REQUIRED",
                        "Your selected role cannot approve Legal workflows.",
                    )
                    .into());
                }
                if ports.same_person(actor, &row.created_by).await?
                    || ports.same_person(actor, &row.updated_by).await?
                {
                    return Err(forbidden(
                        "LEGAL_INDEPENDENT_REVIEW",
                        "An independent reviewer must decide.",
                    )
                    .into());
                }
                if let Some(provided) = &command.data
                    && provided.iter().any(|(field, value)| {
                        field != "evidence" && value.as_str() != data_text(&row.data, field)
                    }) {
                        return Err(conflict(
                            "LEGAL_REVIEW_CONTENT_CHANGED",
                            "Return substantive changes for a new independent review.",
                        )
                        .into());
                    }
            }
            if command.category == "privacy_case"
                && let Some(error) = privacy_decision_error(&data, &target) {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "LEGAL_PRIVACY_REVIEW_REQUIRED",
                        error,
                    )
                    .into());
                }
            if command.category == "counsel_entry"
                && data_text(&data, "entryType") != "conflict"
                && target == "approved"
            {
                if !ports.conflict_cleared(&command.id).await? {
                    return Err(legal_invalid(
                        "Clear the conflict review before approving fees or time.",
                    )
                    .into());
                }
                if ["fee", "invoice"].contains(&data_text(&data, "entryType")) {
                    let total = ports.approved_fees(&command.id, &row.id).await?;
                    let amount_text = data_text(&data, "amount").trim();
                    let amount: i128 = if amount_text.is_empty() {
                        0
                    } else {
                        amount_text.parse().map_err(|_| {
                            legal_invalid("Use nonnegative whole units for numeric workflow fields.")
                        })?
                    };
                    if i128::from(total) + amount > budget_amount(&item.data)? {
                        return Err(legal_invalid(
                            "Approved fees would exceed the counsel budget. Update and review the budget first.",
                        )
                        .into());
                    }
                }
            }
            target
        } else {
            row.state.clone()
        };
        if command.category == "privacy_case"
            && !row.data.get("knownAt").is_none_or(|v| v.is_empty())
            && data.get("knownAt") != row.data.get("knownAt")
            && command.reason.trim().is_empty()
        {
            return Err(conflict(
                "LEGAL_PRIVACY_CORRECTION_REQUIRED",
                "Explain the correction to the known event time.",
            )
            .into());
        }
        let version = row.version + 1;
        let data_json = serde_json::to_string(&data)
            .map_err(|_| legal_invalid("Complete the workflow fields."))?;
        ports
            .update_feature(
                actor,
                &command.category,
                &row.id,
                row.version,
                &state,
                &data_json,
                now,
            )
            .await?;
        snapshot = snapshot_json(FeatureSnapshot {
            id: &row.id,
            item_id: &command.id,
            category: &command.category,
            title: &row.title,
            owner_id: &row.owner_id,
            due_date: row.due_date.as_deref(),
            state: &state,
            version,
            data: &data,
            created_by: &row.created_by,
            updated_by: actor.user_id.as_str(),
            updated_at: now,
        });
        snapshot_id = row.id.clone();
        snapshot_title = row.title.clone();
        snapshot_state = state;
        snapshot_version = version;
    }

    let history_id = identifiers.next().as_str().to_owned();
    ports
        .record_feature_history(
            actor,
            &history_id,
            &command.id,
            &snapshot_id,
            &command.category,
            snapshot_version,
            &snapshot,
            &command.reason,
            now,
        )
        .await?;
    let version = item.version + 1;
    let result = json!({"id": command.id, "version": version});
    let note = format!("{}: {} → {}", spec.label, snapshot_title, snapshot_state);
    let event_id = identifiers.next().as_str().to_owned();
    ports
        .commit(
            actor,
            key,
            request_hash,
            operation,
            &command.id,
            version,
            command.expected_version,
            &event_id,
            &note,
            result,
            now,
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };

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

    struct Ids(u64);
    impl IdentifierSource for Ids {
        fn next(&mut self) -> RecordId {
            self.0 += 1;
            RecordId::new(format!("id-{}", self.0)).unwrap()
        }
    }

    #[derive(Default)]
    struct Fake {
        replay: Option<Value>,
        item: Option<FeatureItemRow>,
        row: Option<FeatureRow>,
        enabled: bool,
        editor: bool,
        eligible: bool,
        member: bool,
        document: bool,
        conflict: bool,
        fees: i64,
        same_person_alt: Option<String>,
        created: bool,
        committed: Option<Value>,
        replay_actor: Option<LegalAuxiliaryActor>,
        replay_operation: Option<String>,
        replay_aggregate: Option<String>,
        commit_operation: Option<String>,
        commit_aggregate: Option<String>,
    }

    macro_rules! ok {
        ($value:expr) => {
            Box::pin(async move { Ok($value) })
        };
    }

    impl LegalFeaturePorts for Fake {
        fn replay<'a>(
            &'a mut self,
            actor: &'a LegalAuxiliaryActor,
            _k: &'a CommandKey,
            _h: &'a str,
            operation: &'a str,
            aggregate: &'a str,
            _r: &'a Value,
        ) -> FeaturesFuture<'a, Option<Value>> {
            self.replay_actor = Some(actor.clone());
            self.replay_operation = Some(operation.to_owned());
            self.replay_aggregate = Some(aggregate.to_owned());
            ok!(self.replay.clone())
        }
        fn item<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _i: &'a str,
        ) -> FeaturesFuture<'a, Option<FeatureItemRow>> {
            ok!(self.item.clone())
        }
        fn same_person<'a>(
            &'a mut self,
            actor: &'a LegalAuxiliaryActor,
            user_id: &'a str,
        ) -> FeaturesFuture<'a, bool> {
            let same = actor.user_id.as_str() == user_id
                || self.same_person_alt.as_deref() == Some(user_id);
            Box::pin(async move { Ok(same) })
        }
        fn enabled<'a>(&'a mut self, _a: &'a LegalAuxiliaryActor) -> FeaturesFuture<'a, bool> {
            ok!(self.enabled)
        }
        fn editor<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _i: &'a str,
        ) -> FeaturesFuture<'a, bool> {
            ok!(self.editor)
        }
        fn guard_changes<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _i: &'a str,
            _v: i64,
            _e: bool,
        ) -> FeaturesFuture<'a, ()> {
            ok!(())
        }
        fn person_eligible<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _u: &'a str,
            _b: Option<&'a str>,
            _d: Option<&'a str>,
        ) -> FeaturesFuture<'a, bool> {
            ok!(self.eligible)
        }
        fn owner_membership<'a>(
            &'a mut self,
            _i: &'a str,
            _u: &'a str,
        ) -> FeaturesFuture<'a, bool> {
            ok!(self.member)
        }
        fn attached_document<'a>(
            &'a mut self,
            _d: &'a str,
            _i: &'a str,
        ) -> FeaturesFuture<'a, bool> {
            ok!(self.document)
        }
        fn feature_row<'a>(
            &'a mut self,
            _c: &'a str,
            _f: &'a str,
            _i: &'a str,
        ) -> FeaturesFuture<'a, Option<FeatureRow>> {
            ok!(self.row.clone())
        }
        fn create_feature<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _c: &'a str,
            _id: &'a str,
            _i: &'a str,
            _t: &'a str,
            _o: &'a str,
            _d: Option<&'a str>,
            _s: &'a str,
            _j: &'a str,
            _n: i64,
        ) -> FeaturesFuture<'a, ()> {
            self.created = true;
            ok!(())
        }
        fn conflict_cleared<'a>(&'a mut self, _i: &'a str) -> FeaturesFuture<'a, bool> {
            ok!(self.conflict)
        }
        fn approved_fees<'a>(&'a mut self, _i: &'a str, _e: &'a str) -> FeaturesFuture<'a, i64> {
            ok!(self.fees)
        }
        fn update_feature<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _c: &'a str,
            _id: &'a str,
            _v: i64,
            _s: &'a str,
            _j: &'a str,
            _n: i64,
        ) -> FeaturesFuture<'a, ()> {
            ok!(())
        }
        fn record_feature_history<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _id: &'a str,
            _i: &'a str,
            _f: &'a str,
            _c: &'a str,
            _v: i64,
            _s: &'a str,
            _r: &'a str,
            _n: i64,
        ) -> FeaturesFuture<'a, ()> {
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
            _e: i64,
            _ev: &'a str,
            _n: &'a str,
            result: Value,
            _now: i64,
        ) -> FeaturesFuture<'a, Value> {
            self.commit_operation = Some(operation.to_owned());
            self.commit_aggregate = Some(aggregate.to_owned());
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
        let mut ids = Ids(0);
        let future =
            execute_feature_command(fake, actor, &key, "hash", &raw, &mut ids, 1_767_225_600_000);
        use std::sync::Arc;
        use std::task::{Context, Poll, Wake};
        struct Nop;
        impl Wake for Nop {
            fn wake(self: Arc<Self>) {}
        }
        let waker = Arc::new(Nop).into();
        let mut cx = Context::from_waker(&waker);
        let mut future = Box::pin(future);
        let result = loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => break value,
                Poll::Pending => std::thread::yield_now(),
            }
        };
        match result {
            Ok(value) => Ok(value),
            Err(PgTransactionError::Business(error)) => Err(error),
            Err(PgTransactionError::Persistence(error)) => {
                panic!("unexpected persistence error: {error:?}")
            }
        }
    }

    fn intake_fake() -> Fake {
        Fake {
            item: Some(FeatureItemRow {
                kind: "request".into(),
                version: 2,
                branch_id: None,
                department_id: None,
                data: json!({}),
            }),
            enabled: true,
            editor: true,
            eligible: true,
            member: true,
            document: true,
            ..Fake::default()
        }
    }

    fn intake_row() -> FeatureRow {
        FeatureRow {
            id: "feature-one".into(),
            title: "Provide details".into(),
            owner_id: "owner-one".into(),
            due_date: None,
            state: "requested".into(),
            version: 1,
            data: [("question".to_owned(), "Details?".to_owned())].into(),
            created_by: "creator-one".into(),
            updated_by: "creator-one".into(),
        }
    }

    #[test]
    fn create_commits_and_requires_document_for_custody() {
        let mut fake = intake_fake();
        let raw = json!({
            "action":"feature.create","id":"item-one","expectedVersion":2,
            "category":"intake","title":"Provide details","ownerId":"owner-one",
            "dueDate":null,"data":{"question":"Details?"}
        });
        let out = run(&mut fake, &actor(&["legal.read", "legal.edit"]), raw).unwrap();
        assert!(fake.created);
        assert_eq!(out["version"], 3);
        // Custody without an attached document fails closed.
        fake.item = Some(FeatureItemRow {
            kind: "matter".into(),
            ..fake.item.clone().unwrap()
        });
        fake.document = false;
        let raw = json!({
            "action":"feature.create","id":"item-one","expectedVersion":2,
            "category":"custody","title":"Transfer evidence","ownerId":"owner-one",
            "data":{"documentId":"doc-one","from":"a","to":"b","purpose":"p"}
        });
        assert!(run(&mut fake, &actor(&["legal.read", "legal.edit"]), raw).is_err());
    }

    #[test]
    fn transition_requires_evidence_and_response() {
        let mut fake = intake_fake();
        fake.row = Some(intake_row());
        let raw = json!({
            "action":"feature.transition","id":"item-one","expectedVersion":2,
            "category":"intake","featureId":"feature-one","featureVersion":1,
            "state":"responded","data":{"evidence":"receipt"}
        });
        let err = run(&mut fake, &actor(&["legal.read", "legal.edit"]), raw).unwrap_err();
        assert_eq!(err.code, "LEGAL_INVALID");
        let raw = json!({
            "action":"feature.transition","id":"item-one","expectedVersion":2,
            "category":"intake","featureId":"feature-one","featureVersion":1,
            "state":"responded","data":{"evidence":"receipt","response":"Here"}
        });
        assert!(run(&mut fake, &actor(&["legal.read", "legal.edit"]), raw).is_ok());
    }

    #[test]
    fn owner_response_cannot_change_other_fields() {
        let mut fake = intake_fake();
        fake.row = Some(FeatureRow {
            owner_id: "user-one".into(),
            ..intake_row()
        });
        let raw = json!({
            "action":"feature.update","id":"item-one","expectedVersion":2,
            "category":"intake","featureId":"feature-one","featureVersion":1,
            "data":{"question":"Changed?"}
        });
        let err = run(&mut fake, &actor(&["legal.read"]), raw).unwrap_err();
        assert_eq!(err.code, "LEGAL_INVALID");
        let raw = json!({
            "action":"feature.update","id":"item-one","expectedVersion":2,
            "category":"intake","featureId":"feature-one","featureVersion":1,
            "data":{"response":"Answer"}
        });
        assert!(run(&mut fake, &actor(&["legal.read"]), raw).is_ok());
    }

    #[test]
    fn version_conflict_and_requester_scope_fail() {
        let mut fake = intake_fake();
        fake.row = Some(intake_row());
        let raw = json!({
            "action":"feature.update","id":"item-one","expectedVersion":2,
            "category":"intake","featureId":"feature-one","featureVersion":9,
            "data":{"response":"Answer"}
        });
        let err = run(&mut fake, &actor(&["legal.read", "legal.edit"]), raw).unwrap_err();
        assert_eq!(err.code, "LEGAL_VERSION_CONFLICT");
        let mut requester = actor(&["legal.read"]);
        requester.role = "legal_requester".into();
        let raw = json!({
            "action":"feature.update","id":"item-one","expectedVersion":2,
            "category":"intake","featureId":"feature-one","featureVersion":1,
            "data":{"response":"Answer"}
        });
        let err = run(&mut fake, &requester, raw).unwrap_err();
        assert_eq!(err.code, "LEGAL_REQUESTER_SCOPE");
    }

    #[test]
    fn independent_review_needs_legal_approve() {
        let mut fake = intake_fake();
        fake.item = Some(FeatureItemRow {
            kind: "matter".into(),
            ..fake.item.clone().unwrap()
        });
        fake.row = Some(FeatureRow {
            id: "feature-one".into(),
            title: "Court filing".into(),
            owner_id: "owner-one".into(),
            due_date: None,
            state: "review".into(),
            version: 2,
            data: [
                ("eventType".to_owned(), "filing".to_owned()),
                ("authority".to_owned(), "Court".to_owned()),
                ("details".to_owned(), "File".to_owned()),
                ("evidence".to_owned(), "receipt".to_owned()),
            ]
            .into(),
            created_by: "creator-one".into(),
            updated_by: "creator-one".into(),
        });
        let raw = json!({
            "action":"feature.transition","id":"item-one","expectedVersion":2,
            "category":"case_event","featureId":"feature-one","featureVersion":2,
            "state":"approved"
        });
        let err = run(
            &mut fake,
            &actor(&["legal.read", "legal.edit"]),
            raw.clone(),
        )
        .unwrap_err();
        assert_eq!(err.code, "PERMISSION_REQUIRED");
        assert!(
            run(
                &mut fake,
                &actor(&["legal.read", "legal.edit", "legal.approve"]),
                raw
            )
            .is_ok()
        );
    }

    #[test]
    fn independent_review_rejects_same_person_under_an_alternate_user_id() {
        let mut fake = intake_fake();
        fake.item = Some(FeatureItemRow {
            kind: "matter".into(),
            ..fake.item.clone().unwrap()
        });
        fake.row = Some(FeatureRow {
            id: "feature-one".into(),
            title: "Court filing".into(),
            owner_id: "owner-one".into(),
            due_date: None,
            state: "review".into(),
            version: 2,
            data: [
                ("eventType".to_owned(), "filing".to_owned()),
                ("authority".to_owned(), "Court".to_owned()),
                ("details".to_owned(), "File".to_owned()),
                ("evidence".to_owned(), "receipt".to_owned()),
            ]
            .into(),
            created_by: "user-alt".into(),
            updated_by: "user-alt".into(),
        });
        fake.same_person_alt = Some("user-alt".into());
        let raw = json!({
            "action":"feature.transition","id":"item-one","expectedVersion":2,
            "category":"case_event","featureId":"feature-one","featureVersion":2,
            "state":"approved"
        });
        let err = run(
            &mut fake,
            &actor(&["legal.read", "legal.edit", "legal.approve"]),
            raw,
        )
        .unwrap_err();
        assert_eq!(err.code, "LEGAL_INDEPENDENT_REVIEW");
        assert!(fake.committed.is_none());
    }

    #[test]
    fn owner_response_accepts_assigned_recipient_under_an_alternate_user_id() {
        let mut fake = intake_fake();
        fake.row = Some(FeatureRow {
            owner_id: "user-alt".into(),
            ..intake_row()
        });
        let raw = json!({
            "action":"feature.update","id":"item-one","expectedVersion":2,
            "category":"intake","featureId":"feature-one","featureVersion":1,
            "data":{"response":"Answer"}
        });
        let err = run(&mut fake, &actor(&["legal.read"]), raw.clone()).unwrap_err();
        assert_eq!(err.code, "PERMISSION_REQUIRED");
        fake.same_person_alt = Some("user-alt".into());
        assert!(run(&mut fake, &actor(&["legal.read"]), raw).is_ok());
        assert!(fake.committed.is_some());
    }

    #[test]
    fn replay_receives_caller_actor_operation_and_aggregate() {
        let mut fake = intake_fake();
        fake.replay = Some(json!({"id": "item-one", "version": 3}));
        let raw = json!({
            "action":"feature.create","id":"item-one","expectedVersion":2,
            "category":"intake","title":"Provide details","ownerId":"owner-one",
            "dueDate":null,"data":{"question":"Details?"}
        });
        let home = actor(&["legal.read", "legal.edit"]);
        let out = run(&mut fake, &home, raw.clone()).unwrap();
        assert_eq!(out["version"], 3);
        assert_eq!(fake.replay_actor.as_ref(), Some(&home));
        assert_eq!(fake.replay_operation.as_deref(), Some("feature.create"));
        assert_eq!(fake.replay_aggregate.as_deref(), Some("item-one"));
        let mut foreign = home.clone();
        foreign.company_id = CompanyId::new("company-two").unwrap();
        foreign.user_id = UserId::new("user-two").unwrap();
        foreign.assignment_id = AssignmentId::new("assignment-two").unwrap();
        let _ = run(&mut fake, &foreign, raw);
        assert_eq!(fake.replay_actor.as_ref(), Some(&foreign));
        assert_eq!(fake.replay_operation.as_deref(), Some("feature.create"));
        assert_eq!(fake.replay_aggregate.as_deref(), Some("item-one"));
    }

    #[test]
    fn replay_operation_and_aggregate_match_commit() {
        let mut fake = intake_fake();
        let raw = json!({
            "action":"feature.create","id":"item-one","expectedVersion":2,
            "category":"intake","title":"Provide details","ownerId":"owner-one",
            "dueDate":null,"data":{"question":"Details?"}
        });
        assert!(
            run(&mut fake, &actor(&["legal.read", "legal.edit"]), raw).is_ok()
        );
        assert_eq!(fake.replay_operation, fake.commit_operation);
        assert_eq!(fake.replay_aggregate, fake.commit_aggregate);
        assert_eq!(fake.replay_operation.as_deref(), Some("feature.create"));
        assert_eq!(fake.replay_aggregate.as_deref(), Some("item-one"));
        assert_eq!(fake.committed, Some(json!({"id": "item-one", "version": 3})));
    }

    #[test]
    fn blank_fee_amount_approves_at_zero_and_non_numeric_fails() {
        let mut fake = intake_fake();
        fake.item = Some(FeatureItemRow {
            kind: "counsel".into(),
            data: json!({"budget": "1000"}),
            ..fake.item.clone().unwrap()
        });
        fake.conflict = true;
        fake.row = Some(FeatureRow {
            id: "feature-one".into(),
            title: "Fee entry".into(),
            owner_id: "owner-one".into(),
            due_date: None,
            state: "submitted".into(),
            version: 1,
            data: [
                ("entryType".to_owned(), "fee".to_owned()),
                ("description".to_owned(), "Work".to_owned()),
                ("amount".to_owned(), String::new()),
            ]
            .into(),
            created_by: "creator-one".into(),
            updated_by: "creator-one".into(),
        });
        let raw = json!({
            "action":"feature.transition","id":"item-one","expectedVersion":2,
            "category":"counsel_entry","featureId":"feature-one","featureVersion":1,
            "state":"approved"
        });
        let approver = actor(&["legal.read", "legal.edit", "legal.approve"]);
        assert!(run(&mut fake, &approver, raw.clone()).is_ok());
        fake.row
            .as_mut()
            .unwrap()
            .data
            .insert("amount".into(), "12.5".into());
        let err = run(&mut fake, &approver, raw).unwrap_err();
        assert_eq!(err.code, "LEGAL_INVALID");
    }

    #[test]
    fn reason_length_counts_utf16_units() {
        let raw = json!({
            "action":"feature.update","id":"item-one","expectedVersion":2,
            "category":"intake","reason":"\u{1f600}".repeat(2001)
        });
        let err = parse_feature_command(&raw).unwrap_err();
        assert_eq!(err.code, "LEGAL_REQUEST_INVALID");
        let raw = json!({
            "action":"feature.update","id":"item-one","expectedVersion":2,
            "category":"intake","reason":"\u{1f600}".repeat(2000)
        });
        assert!(parse_feature_command(&raw).is_ok());
    }
}
