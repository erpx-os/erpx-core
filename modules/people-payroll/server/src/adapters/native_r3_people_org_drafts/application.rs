//! Ports and retained gate order for the organization draft
//! writes (`organizationDraftApi`): open, save/discard/rebase,
//! preview, submit and continue. Owner Pg reads/writes live in
//! `postgres`; the organization-data projection is Pg-implemented
//! here over owner reads, while department relocation preview/save,
//! GPO rules (native HTTP) and legacy lifecycle cancellation stay
//! composition ports (fail-closed impls exported — see lane
//! report). The scheduled-drain worker (`drainOrganizationDrafts`)
//! is not an HTTP route and is out of this slice's scope.

use super::domain::{
    AccessData, DraftActor, Mapping, changed, changed_code, components, draft_graph_blockers,
    draft_key, empty_draft, field_opt_str, field_str, hash_value, organization_draft_diff,
    person_placement, project_organization, relevant, relocation_input, remap_definition,
    require_draft_authority, snapshot, source_snapshot, unavailable,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use std::{collections::BTreeSet, future::Future, pin::Pin, sync::Arc};

pub type DraftFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, PartialEq)]
pub struct StoredDraft {
    pub id: String,
    pub company_id: String,
    pub owner_id: String,
    pub state: String,
    pub version: i64,
    pub definition: Value,
    pub base_snapshot: Value,
    pub created_at: i64,
    pub updated_at: i64,
}

impl StoredDraft {
    pub fn to_value(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "company_id": self.company_id,
            "owner_id": self.owner_id,
            "state": self.state,
            "version": self.version,
            "definition": self.definition,
            "base_snapshot": self.base_snapshot,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestRow {
    pub id: String,
    pub item_keys: Vec<String>,
    pub state: String,
    pub last_error: Option<String>,
    pub change_id: Option<String>,
}

impl RequestRow {
    pub fn to_value(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "item_keys": self.item_keys,
            "state": self.state,
            "last_error": self.last_error,
            "change_id": self.change_id,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuleFacts {
    pub policies: Vec<Value>,
    pub leave: Vec<Value>,
    pub assignments: Vec<Value>,
}

impl RuleFacts {
    pub fn to_value(&self) -> Value {
        serde_json::json!({
            "policies": self.policies,
            "leave": self.leave,
            "assignments": self.assignments,
        })
    }
}

pub struct SaveRow<'a> {
    pub company_id: &'a str,
    pub id: &'a str,
    pub version: i64,
    pub definition_json: &'a str,
    pub base_json: &'a str,
    pub discard: bool,
    pub now_ms: i64,
}

pub struct DeptRow<'a> {
    pub actor: &'a DraftActor,
    pub draft_id: &'a str,
    pub request_id: &'a str,
    pub item_key: &'a str,
    pub definition_json: &'a str,
    pub change_id: &'a str,
    pub saved_actor_json: &'a str,
    pub effective_at: i64,
    pub now_ms: i64,
}

pub struct GroupRow<'a> {
    pub actor: &'a DraftActor,
    pub draft_id: &'a str,
    pub request_id: &'a str,
    pub item_keys_json: &'a str,
    pub definition_json: &'a str,
    pub baseline_json: &'a str,
    pub dependencies_json: &'a str,
    pub state: &'a str,
    pub saved_actor_json: &'a str,
    pub effective_at: i64,
    pub now_ms: i64,
}

pub struct SaveInput<'a> {
    pub id: &'a str,
    pub expected_version: i64,
    pub definition: &'a Value,
    pub discard: bool,
    pub rebase: bool,
    pub now_ms: i64,
}

/// Draft persistence on the holding pool (organization owner
/// statements). Each method mirrors one retained port call.
pub trait DraftStore: Send + Sync {
    fn draft_read<'a>(
        &'a self,
        actor: &'a DraftActor,
        id: Option<&'a str>,
    ) -> DraftFuture<'a, Option<StoredDraft>>;
    fn requests<'a>(&'a self, draft_id: &'a str) -> DraftFuture<'a, Vec<RequestRow>>;
    fn recent<'a>(&'a self, actor: &'a DraftActor) -> DraftFuture<'a, Vec<Value>>;
    fn open_draft<'a>(
        &'a self,
        actor: &'a DraftActor,
        id: &'a str,
        definition_json: &'a str,
        now_ms: i64,
    ) -> DraftFuture<'a, ()>;
    fn save_draft<'a>(&'a self, row: SaveRow<'a>) -> DraftFuture<'a, Option<StoredDraft>>;
    fn policy_facts<'a>(&'a self, company_id: &'a str) -> DraftFuture<'a, RuleFacts>;
    fn lifecycle_cases<'a>(&'a self, company_id: &'a str) -> DraftFuture<'a, Vec<Value>>;
    fn pending_positions<'a>(&'a self, company_id: &'a str) -> DraftFuture<'a, Vec<String>>;
    fn reservations<'a>(&'a self, company_id: &'a str) -> DraftFuture<'a, Vec<(String, String)>>;
    fn has_leave_default<'a>(
        &'a self,
        company_id: &'a str,
        level_id: Option<&'a str>,
    ) -> DraftFuture<'a, bool>;
    fn insert_department_request<'a>(&'a self, row: DeptRow<'a>) -> DraftFuture<'a, ()>;
    fn insert_group_request<'a>(&'a self, row: GroupRow<'a>) -> DraftFuture<'a, ()>;
    fn reserve_entity<'a>(
        &'a self,
        actor: &'a DraftActor,
        kind: &'a str,
        entity_id: &'a str,
        request_id: &'a str,
        now_ms: i64,
    ) -> DraftFuture<'a, ()>;
    fn replay_submit<'a>(
        &'a self,
        key: &'a str,
        draft_id: &'a str,
        payload: &'a Value,
    ) -> DraftFuture<'a, Option<Value>>;
    fn commit_submit<'a>(
        &'a self,
        actor: &'a DraftActor,
        draft_id: &'a str,
        version: i64,
        key: &'a str,
        payload: &'a Value,
        now_ms: i64,
    ) -> DraftFuture<'a, Value>;
    fn applied_mapping<'a>(
        &'a self,
        company_id: &'a str,
        change_id: &'a str,
    ) -> DraftFuture<'a, Option<String>>;
}

/// Organization access data port (Pg-implemented in `postgres`).
pub trait OrgDataPort: Send + Sync {
    fn data<'a>(&'a self, actor: &'a DraftActor, now_ms: i64) -> DraftFuture<'a, AccessData>;
    fn local_date<'a>(
        &'a self,
        effective_at: i64,
        timezone: &'a str,
    ) -> DraftFuture<'a, String>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct RelocationPreview {
    pub impact: Value,
    pub preview_snapshot: String,
    pub source_branch_id: Option<String>,
    pub destination_branch_id: Option<String>,
}

impl RelocationPreview {
    pub fn to_value(&self) -> Value {
        serde_json::json!({
            "impact": self.impact,
            "previewSnapshot": self.preview_snapshot,
            "sourceBranchId": self.source_branch_id,
            "destinationBranchId": self.destination_branch_id,
        })
    }
}

/// Department relocation port (organization node-change owner).
pub trait RelocationPort: Send + Sync {
    fn preview<'a>(
        &'a self,
        actor: &'a DraftActor,
        input: &'a Value,
    ) -> DraftFuture<'a, RelocationPreview>;
    fn save_department<'a>(
        &'a self,
        actor: &'a DraftActor,
        input: &'a Value,
        key: &'a str,
    ) -> DraftFuture<'a, String>;
}

pub struct FailClosedRelocation;

impl RelocationPort for FailClosedRelocation {
    fn preview<'a>(
        &'a self,
        _actor: &'a DraftActor,
        _input: &'a Value,
    ) -> DraftFuture<'a, RelocationPreview> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_ORGANIZATION_UNAVAILABLE",
                "The native organization service is unavailable.",
            ))
        })
    }
    fn save_department<'a>(
        &'a self,
        _actor: &'a DraftActor,
        _input: &'a Value,
        _key: &'a str,
    ) -> DraftFuture<'a, String> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_ORGANIZATION_UNAVAILABLE",
                "The native organization service is unavailable.",
            ))
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpoRule {
    pub id: String,
    pub active: bool,
    pub target_kind: String,
    pub target_id: String,
}

/// GPO rules port (native position-GPO HTTP service).
pub trait GpoPort: Send + Sync {
    fn rules<'a>(
        &'a self,
        actor: &'a DraftActor,
        company_id: &'a str,
    ) -> DraftFuture<'a, Vec<GpoRule>>;
}

pub struct FailClosedGpo;

impl GpoPort for FailClosedGpo {
    fn rules<'a>(
        &'a self,
        _actor: &'a DraftActor,
        _company_id: &'a str,
    ) -> DraftFuture<'a, Vec<GpoRule>> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_POSITION_GPO_REQUIRED",
                "GPO rules require a Holding context.",
            ))
        })
    }
}

/// Legacy lifecycle cancellation port (people-payroll lifecycle
/// owner; the landed lifecycle-writes slice binds here).
pub trait CancelLegacyPort: Send + Sync {
    fn cancel<'a>(
        &'a self,
        actor: &'a DraftActor,
        case_id: &'a str,
        version: i64,
        key: &'a str,
    ) -> DraftFuture<'a, Value>;
}

pub struct FailClosedCancelLegacy;

impl CancelLegacyPort for FailClosedCancelLegacy {
    fn cancel<'a>(
        &'a self,
        _actor: &'a DraftActor,
        _case_id: &'a str,
        _version: i64,
        _key: &'a str,
    ) -> DraftFuture<'a, Value> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PEOPLE_PAYROLL_ORG_DRAFTS_PORT_UNAVAILABLE",
                "The native People Payroll organization draft service is unavailable.",
            ))
        })
    }
}

/// Leave-recommendation count port (Pg-implemented in `postgres`
/// over the staff-default reads + pure recommendation logic).
pub trait RecommendationPort: Send + Sync {
    fn count<'a>(
        &'a self,
        actor: &'a DraftActor,
        definition: &'a Value,
        person: &'a Value,
        prior: &'a Value,
        accept_leave: bool,
        now_ms: i64,
    ) -> DraftFuture<'a, usize>;
}

pub struct DraftPorts {
    pub store: Arc<dyn DraftStore>,
    pub data: Arc<dyn OrgDataPort>,
    pub relocation: Arc<dyn RelocationPort>,
    pub gpo: Arc<dyn GpoPort>,
    pub cancel_legacy: Arc<dyn CancelLegacyPort>,
    pub recommendation: Arc<dyn RecommendationPort>,
}

fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, code, message)
}

fn is_business(error: &BusinessError) -> bool {
    error.kind != FailureKind::Unavailable
}

fn definition_items(definition: &Value) -> Vec<Value> {
    definition
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

pub(crate) fn take_leave(definition: &Value, engagement_id: &str) -> bool {
    if let Some(value) = definition
        .get("leave")
        .and_then(|leave| leave.get(engagement_id))
        .and_then(Value::as_bool)
    {
        return value;
    }
    definition_items(definition)
        .iter()
        .find(|item| {
            field_str(item, "kind").as_deref() == Some("person")
                && field_str(item, "id").as_deref() == Some(engagement_id)
        })
        .and_then(|item| item.get("acceptRecommendedLeave"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

async fn policies_and_leave(
    ports: &DraftPorts,
    actor: &DraftActor,
    definition: &Value,
    data: &AccessData,
) -> Result<RuleFacts, BusinessError> {
    let facts = ports.store.policy_facts(&actor.company_id).await?;
    let keys = relevant(data, definition);
    let assignments = facts
        .assignments
        .iter()
        .filter(|row| {
            let engagement_id = field_str(row, "engagement_id").unwrap_or_default();
            keys.people.contains(&engagement_id) && take_leave(definition, &engagement_id)
        })
        .cloned()
        .collect();
    Ok(RuleFacts {
        policies: facts.policies,
        leave: facts.leave,
        assignments,
    })
}

pub struct Prepared {
    pub data: AccessData,
    pub diff: Vec<Value>,
    pub blockers: Vec<String>,
    pub legacy: Vec<Value>,
    pub leave_impact: Vec<Value>,
    pub affected_people: Vec<Value>,
    pub policy_impact: Value,
    pub token: String,
    pub relocations: Vec<(String, RelocationPreview)>,
}

/// Retained `prepare()` (blockers, legacy fence, reservations,
/// relocation previews, leave impact, GPO policy impact, token).
pub async fn prepare(
    ports: &DraftPorts,
    actor: &DraftActor,
    definition: &Value,
    now_ms: i64,
) -> Result<Prepared, BusinessError> {
    let data = ports.data.data(actor, now_ms).await?;
    let projected = project_organization(&data, definition);
    let diff = organization_draft_diff(&data, definition);
    let mut blockers: Vec<String> = Vec::new();
    for entry in &diff {
        let label = field_str(entry, "label").unwrap_or_default();
        if let Some(items) = entry.get("blockers").and_then(Value::as_array) {
            for blocker in items {
                if let Some(text) = blocker.as_str() {
                    blockers.push(format!("{label}: {text}"));
                }
            }
        }
    }
    let timezone = field_str(definition, "timezone")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            unavailable(
                "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
                "The native People Payroll organization draft service is unavailable.",
            )
        })?;
    let effective_at = definition
        .get("effectiveAt")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let date = ports.data.local_date(effective_at, &timezone).await?;
    for blocker in draft_graph_blockers(&data, definition, &date) {
        blockers.push(blocker);
    }
    if definition_items(definition).is_empty() {
        blockers.push("Add at least one change.".to_owned());
    }
    let reason = definition
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if reason.trim().chars().count() < 3 {
        blockers.push("Enter a reason of at least three characters.".to_owned());
    }
    let keys = relevant(&data, definition);
    let changed = super::domain::changed_people(&data, &projected);
    for person in &changed {
        let person_id = field_str(person, "person_id").unwrap_or_default();
        let count = data
            .people
            .iter()
            .filter(|row| field_str(row, "person_id").as_deref() == Some(person_id.as_str()))
            .count();
        if count != 1 {
            blockers.push("Each affected person must have one current engagement.".to_owned());
            break;
        }
    }
    let mut option_keys: Vec<String> = Vec::new();
    if let Some(managers) = definition.get("managers").and_then(Value::as_object) {
        option_keys.extend(managers.keys().cloned());
    }
    if let Some(leave) = definition.get("leave").and_then(Value::as_object) {
        option_keys.extend(leave.keys().cloned());
    }
    if option_keys.iter().any(|id| !keys.people.contains(id)) {
        blockers.push("Manager and leave choices must belong to affected employees.".to_owned());
    }
    let mut legacy: Vec<Value> = Vec::new();
    let cases = ports.store.lifecycle_cases(&actor.company_id).await?;
    for case in &cases {
        let engagement_id = field_str(case, "engagement_id").unwrap_or_default();
        let case_definition =
            super::domain::decode_value(case.get("definition").unwrap_or(&Value::Null));
        let definition_position = field_str(&case_definition, "positionId").unwrap_or_default();
        if !keys.people.contains(&engagement_id) && !keys.positions.contains(&definition_position) {
            continue;
        }
        let item = definition_items(definition).into_iter().find(|item| {
            field_str(item, "kind").as_deref() == Some("person")
                && field_str(item, "id").as_deref() == Some(engagement_id.as_str())
        });
        let workflow = field_str(case, "workflow").unwrap_or_default();
        let status = field_str(case, "status").unwrap_or_default();
        let version = super::domain::field_i64(case, "version").unwrap_or(0);
        if workflow == "legacy" && item.is_some() {
            legacy.push(serde_json::json!({
                "engagementId": engagement_id,
                "id": case.get("id").cloned().unwrap_or(Value::Null),
                "version": version,
                "status": status,
            }));
            let legacy_supersede = item
                .as_ref()
                .and_then(|item| item.get("supersedeLegacyCase"));
            let matches = legacy_supersede
                .and_then(|value| value.get("id"))
                .and_then(Value::as_str)
                .is_some_and(|id| Some(id) == case.get("id").and_then(Value::as_str))
                && legacy_supersede
                    .and_then(|value| value.get("expectedVersion"))
                    .and_then(Value::as_i64)
                    == Some(version);
            if !matches {
                blockers.push("Confirm replacement of the older access request.".to_owned());
            }
        } else if status != "draft" {
            blockers.push(
                "An affected employee or position already has an open HR request.".to_owned(),
            );
        }
    }
    let pending = ports.store.pending_positions(&actor.company_id).await?;
    if pending.iter().any(|id| keys.positions.contains(id)) {
        blockers.push("An affected position already has a scheduled move.".to_owned());
    }
    let reservations = ports.store.reservations(&actor.company_id).await?;
    if reservations.iter().any(|(kind, entity)| {
        if kind == "person" {
            keys.people.contains(entity)
        } else {
            keys.positions.contains(entity)
        }
    }) {
        blockers.push("An affected item belongs to another confirmed draft.".to_owned());
    }
    let mut relocations: Vec<(String, RelocationPreview)> = Vec::new();
    for item in definition_items(definition)
        .iter()
        .filter(|item| field_str(item, "kind").as_deref() == Some("department"))
    {
        let parked = matches!(item.get("parked"), Some(Value::Bool(true)));
        if parked {
            continue;
        }
        let item_id = field_str(item, "id").unwrap_or_default();
        if !data
            .nodes
            .iter()
            .any(|row| field_str(row, "id").as_deref() == Some(item_id.as_str()))
        {
            continue;
        }
        let input = relocation_input(&data, definition, item);
        match ports.relocation.preview(actor, &input).await {
            Ok(preview) => relocations.push((item_id, preview)),
            Err(error) if is_business(&error) => blockers.push(error.message.to_owned()),
            Err(error) => return Err(error),
        }
    }
    let mut leave_impact: Vec<Value> = Vec::new();
    for person in &changed {
        let engagement_id = field_str(person, "engagement_id").unwrap_or_default();
        let Some(original) = data
            .people
            .iter()
            .find(|row| field_str(row, "engagement_id").as_deref() == Some(engagement_id.as_str()))
            .cloned()
        else {
            continue;
        };
        let accept = take_leave(definition, &engagement_id);
        let legal_name = field_str(person, "legal_name").unwrap_or_default();
        let level_id = field_opt_str(person, "level_id");
        let has_default = ports
            .store
            .has_leave_default(&actor.company_id, level_id.as_deref())
            .await?;
        if accept && !has_default {
            blockers.push(format!("{legal_name}: this Level has no leave default."));
        }
        match ports
            .recommendation
            .count(actor, definition, person, &original, accept, now_ms)
            .await
        {
            Ok(count) => leave_impact.push(serde_json::json!({
                "engagementId": engagement_id,
                "note": if count > 0 {
                    "Apply Level leave default under existing effective-date rules."
                } else {
                    "Existing leave remains."
                },
            })),
            Err(error) if is_business(&error) => {
                blockers.push(format!("{legal_name}: {}", error.message));
            }
            Err(error) => return Err(error),
        }
    }
    let rules = policies_and_leave(ports, actor, definition, &data).await?;
    let gpo_rules = ports.gpo.rules(actor, &actor.company_id).await?;
    let mut before_policies: BTreeSet<String> = BTreeSet::new();
    let mut after_policies: BTreeSet<String> = BTreeSet::new();
    for person in &changed {
        let engagement_id = field_str(person, "engagement_id").unwrap_or_default();
        let before = data
            .people
            .iter()
            .find(|row| field_str(row, "engagement_id").as_deref() == Some(engagement_id.as_str()));
        let from_position = before.and_then(|row| {
            let position_id = field_opt_str(row, "position_id")?;
            data.positions
                .iter()
                .find(|candidate| {
                    field_str(candidate, "id").as_deref() == Some(position_id.as_str())
                })
                .cloned()
        });
        let mut to_position = projected
            .people
            .iter()
            .find(|row| field_str(row, "engagement_id").as_deref() == Some(engagement_id.as_str()))
            .and_then(|row| field_opt_str(row, "position_id"))
            .and_then(|position_id| {
                projected
                    .positions
                    .iter()
                    .find(|candidate| {
                        field_str(candidate, "id").as_deref() == Some(position_id.as_str())
                    })
                    .cloned()
            });
        if let Some(position) = &to_position
            && let Some(department_id) = field_opt_str(position, "department_id")
            && definition_items(definition).iter().any(|item| {
                field_str(item, "kind").as_deref() == Some("department")
                    && field_str(item, "id").as_deref() == Some(department_id.as_str())
            })
        {
            let mut relocated = to_position.take().unwrap();
            if let Some(map) = relocated.as_object_mut() {
                map.insert(
                    "department_id".to_owned(),
                    Value::String(format!("relocated:{department_id}")),
                );
            }
            to_position = Some(relocated);
        }
        for rule in &gpo_rules {
            if let Some(from) = &from_position
                && gpo_matches(rule, from)
            {
                before_policies.insert(format!("{engagement_id}:{}", rule.id));
            }
            if let Some(to) = &to_position
                && gpo_matches(rule, to)
            {
                after_policies.insert(format!("{engagement_id}:{}", rule.id));
            }
        }
    }
    let policy_impact = serde_json::json!({
        "added": after_policies.difference(&before_policies).count(),
        "removed": before_policies.difference(&after_policies).count(),
        "retained": before_policies.intersection(&after_policies).count(),
    });
    let relocation_entries: Vec<Value> = relocations
        .iter()
        .map(|(key, preview)| serde_json::json!([key, preview.to_value()]))
        .collect();
    let token = hash_value(&serde_json::json!({
        "definition": definition,
        "snapshot": snapshot(&data, definition),
        "rules": rules.to_value(),
        "legacy": legacy,
        "relocations": relocation_entries,
    }));
    let affected_people: Vec<Value> = changed
        .iter()
        .map(|person| {
            let engagement_id = field_str(person, "engagement_id").unwrap_or_default();
            let before = data
                .people
                .iter()
                .find(|row| {
                    field_str(row, "engagement_id").as_deref() == Some(engagement_id.as_str())
                })
                .cloned()
                .unwrap_or(Value::Null);
            serde_json::json!({
                "id": engagement_id,
                "name": field_str(person, "legal_name").unwrap_or_default(),
                "before": person_placement(&before),
                "after": person_placement(person),
                "direct": definition_items(definition).iter().any(|item| {
                    field_str(item, "kind").as_deref() == Some("person")
                        && field_str(item, "id").as_deref() == Some(engagement_id.as_str())
                }),
            })
        })
        .collect();
    let mut unique_blockers: Vec<String> = Vec::new();
    for blocker in blockers {
        if !unique_blockers.contains(&blocker) {
            unique_blockers.push(blocker);
        }
    }
    Ok(Prepared {
        data,
        diff,
        blockers: unique_blockers,
        legacy,
        leave_impact,
        affected_people,
        policy_impact,
        token,
        relocations,
    })
}

fn gpo_matches(rule: &GpoRule, position: &Value) -> bool {
    rule.active
        && rule.target_kind == "position"
        && Some(rule.target_id.as_str()) == field_str(position, "id").as_deref()
}

fn saved_actor_json(actor: &DraftActor) -> String {
    // Retained `savedActor` clears authority/assignments/workspaces;
    // the drain worker restores the authorizing actor from this
    // snapshot (approximate WorkContext shape — see lane report).
    serde_json::json!({
        "userId": actor.user_id,
        "companyId": actor.company_id,
        "holdingId": actor.holding_id,
        "assignmentId": actor.assignment_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "scope": {"kind": actor.scope_kind},
        "assignmentScope": actor.assignment_scope,
        "permissions": actor.permissions,
        "assignments": [],
        "workspaces": [],
    })
    .to_string()
}

fn json_string(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn hash_prefix(value: &Value) -> String {
    hash_value(value).chars().take(32).collect()
}

/// Retained `getDraft`.
pub async fn get_draft(
    ports: &DraftPorts,
    actor: &DraftActor,
    id: Option<&str>,
) -> Result<Value, BusinessError> {
    require_draft_authority(actor)?;
    let draft = ports.store.draft_read(actor, id).await?;
    if id.is_some() && draft.is_none() {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "DRAFT_NOT_FOUND",
            "Draft not found.",
        ));
    }
    let requests = match &draft {
        Some(row) => ports.store.requests(&row.id).await?,
        None => Vec::new(),
    };
    let recent = ports.store.recent(actor).await?;
    Ok(serde_json::json!({
        "draft": draft.as_ref().map(StoredDraft::to_value).unwrap_or(Value::Null),
        "requests": requests.iter().map(RequestRow::to_value).collect::<Vec<_>>(),
        "recent": recent,
    }))
}

/// Retained `openDraft` (one active draft per owner; the unique
/// partial index makes concurrent opens converge on the first).
pub async fn open_draft(
    ports: &DraftPorts,
    actor: &DraftActor,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    require_draft_authority(actor)?;
    let id = format!("org-draft-{}", uuid::Uuid::new_v4());
    ports
        .store
        .open_draft(actor, &id, &json_string(&empty_draft(now_ms)), now_ms)
        .await?;
    get_draft(ports, actor, None).await
}

/// Retained `saveDraft`.
pub async fn save_draft(
    ports: &DraftPorts,
    actor: &DraftActor,
    input: SaveInput<'_>,
) -> Result<Value, BusinessError> {
    let SaveInput {
        id,
        expected_version,
        definition,
        discard,
        rebase,
        now_ms,
    } = input;
    require_draft_authority(actor)?;
    let draft = ports
        .store
        .draft_read(actor, Some(id))
        .await?
        .ok_or_else(|| {
            BusinessError::new(FailureKind::NotFound, "DRAFT_NOT_FOUND", "Draft not found.")
        })?;
    if draft.state != "draft" || draft.version != expected_version {
        return Err(changed_code(
            "DRAFT_VERSION_CHANGED",
            "This draft changed in another tab. Reload the saved draft before editing.",
        ));
    }
    let data = ports.data.data(actor, now_ms).await?;
    let mut base = Map::new();
    for item in definition_items(definition) {
        let key = draft_key(&item);
        let value = if !rebase && let Some(existing) = draft.base_snapshot.get(&key) {
            existing.clone()
        } else {
            source_snapshot(&data, &item)
        };
        base.insert(key, value);
    }
    let updated = ports
        .store
        .save_draft(SaveRow {
            company_id: &actor.company_id,
            id,
            version: expected_version,
            definition_json: &json_string(definition),
            base_json: &json_string(&Value::Object(base)),
            discard,
            now_ms,
        })
        .await?;
    let Some(updated) = updated else {
        return Err(changed(
            "This draft changed. Reload before editing.".to_owned(),
        ));
    };
    Ok(serde_json::json!({
        "draft": updated.to_value(),
        "requests": [],
    }))
}

/// Retained `preview`.
pub async fn preview_draft(
    ports: &DraftPorts,
    actor: &DraftActor,
    id: &str,
    version: i64,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    require_draft_authority(actor)?;
    let draft = ports
        .store
        .draft_read(actor, Some(id))
        .await?
        .ok_or_else(|| {
            BusinessError::new(FailureKind::NotFound, "DRAFT_NOT_FOUND", "Draft not found.")
        })?;
    if draft.state != "draft" || draft.version != version {
        return Err(changed_code(
            "DRAFT_VERSION_CHANGED",
            "Reload the latest draft.",
        ));
    }
    let mut prepared = prepare(ports, actor, &draft.definition, now_ms).await?;
    let mut stale_sources: Vec<String> = Vec::new();
    for item in definition_items(&draft.definition) {
        let key = draft_key(&item);
        if let Some(saved) = draft.base_snapshot.get(&key)
            && hash_value(saved) != hash_value(&source_snapshot(&prepared.data, &item))
        {
            stale_sources.push(key);
        }
    }
    if !stale_sources.is_empty() {
        prepared.blockers.push(
            "Source records changed since this draft was arranged. Load the current organization and review again."
                .to_owned(),
        );
    }
    let ready = prepared.blockers.is_empty();
    Ok(serde_json::json!({
        "staleSources": stale_sources,
        "ready": ready,
        "token": prepared.token,
        "version": version,
        "diff": prepared.diff,
        "blockers": prepared.blockers,
        "legacy": prepared.legacy,
        "affectedPeople": prepared.affected_people,
        "leaveImpact": prepared.leave_impact,
        "policyImpact": prepared.policy_impact,
    }))
}

/// Retained `submit`.
pub async fn submit_draft(
    ports: &DraftPorts,
    actor: &DraftActor,
    id: &str,
    version: i64,
    token: &str,
    key: &str,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    require_draft_authority(actor)?;
    let payload = serde_json::json!({"version": version, "token": token});
    if let Some(prior) = ports.store.replay_submit(key, id, &payload).await? {
        return Ok(prior);
    }
    let draft = ports
        .store
        .draft_read(actor, Some(id))
        .await?
        .ok_or_else(|| {
            BusinessError::new(FailureKind::NotFound, "DRAFT_NOT_FOUND", "Draft not found.")
        })?;
    if draft.state != "draft" || draft.version != version {
        return Err(changed_code(
            "DRAFT_VERSION_CHANGED",
            "Reload the latest draft.",
        ));
    }
    let definition = draft.definition.clone();
    let prepared = prepare(ports, actor, &definition, now_ms).await?;
    let stale = definition_items(&definition).iter().any(|item| {
        let key = draft_key(item);
        draft.base_snapshot.get(&key).is_some_and(|saved| {
            hash_value(saved) != hash_value(&source_snapshot(&prepared.data, item))
        })
    });
    if stale {
        return Err(changed(
            "Source records changed since the draft was arranged. Review the current organization."
                .to_owned(),
        ));
    }
    if token != prepared.token || !prepared.blockers.is_empty() {
        let message = if prepared.blockers.is_empty() {
            "The organization changed. Review the draft again.".to_owned()
        } else {
            prepared.blockers.join(" ")
        };
        return Err(changed(message));
    }
    let effective_at = definition
        .get("effectiveAt")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if effective_at < now_ms - 60_000 {
        return Err(changed(
            "Choose a current or future effective time.".to_owned(),
        ));
    }
    for item in definition_items(&definition) {
        if let Some(legacy) = item.get("supersedeLegacyCase") {
            let legacy_id = legacy.get("id").and_then(Value::as_str).unwrap_or_default();
            let legacy_version = legacy
                .get("expectedVersion")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let cancel_key = format!(
                "draft-cancel-{}",
                hash_prefix(&serde_json::json!([
                    id,
                    field_str(&item, "id").unwrap_or_default()
                ]))
            );
            ports
                .cancel_legacy
                .cancel(actor, legacy_id, legacy_version, &cancel_key)
                .await?;
        }
    }
    let saved_actor = saved_actor_json(actor);
    let mut departments: Vec<Mapping> = Vec::new();
    for item in definition_items(&definition)
        .iter()
        .filter(|item| field_str(item, "kind").as_deref() == Some("department"))
    {
        let item_id = field_str(item, "id").unwrap_or_default();
        let child_key = format!(
            "draft-dept-{}",
            hash_prefix(&serde_json::json!([id, item_id]))
        );
        let preview_snapshot = prepared
            .relocations
            .iter()
            .find(|(key, _)| *key == item_id)
            .map(|(_, preview)| preview.preview_snapshot.clone())
            .unwrap_or_default();
        let mut input = relocation_input(&prepared.data, &definition, item);
        if let Some(map) = input.as_object_mut() {
            map.insert(
                "previewSnapshot".to_owned(),
                Value::String(preview_snapshot),
            );
        }
        let change_id = ports
            .relocation
            .save_department(actor, &input, &child_key)
            .await?;
        departments.push(Mapping {
            old_id: item_id.clone(),
            new_id: change_id.clone(),
            branch_id: field_opt_str(item, "branchId").unwrap_or_default(),
        });
        let request_id = format!(
            "draft-request-{}",
            hash_prefix(&serde_json::json!([id, item_id]))
        );
        let single = {
            let mut copy = definition.clone();
            copy["items"] = Value::Array(vec![item.clone()]);
            copy
        };
        ports
            .store
            .insert_department_request(DeptRow {
                actor,
                draft_id: id,
                request_id: &request_id,
                item_key: &draft_key(item),
                definition_json: &json_string(&single),
                change_id: &change_id,
                saved_actor_json: &saved_actor,
                effective_at,
                now_ms,
            })
            .await?;
    }
    for group_items in components(&prepared.data, &definition) {
        let mut group = definition.clone();
        group["items"] = Value::Array(group_items.clone());
        let keys = relevant(&prepared.data, &group);
        if let Some(managers) = definition.get("managers").and_then(Value::as_object) {
            let filtered: Map<String, Value> = managers
                .iter()
                .filter(|(entity_id, _)| keys.people.contains(*entity_id))
                .map(|(entity_id, value)| (entity_id.clone(), value.clone()))
                .collect();
            group["managers"] = Value::Object(filtered);
        }
        if let Some(leave) = definition.get("leave").and_then(Value::as_object) {
            let filtered: Map<String, Value> = leave
                .iter()
                .filter(|(entity_id, _)| keys.people.contains(*entity_id))
                .map(|(entity_id, value)| (entity_id.clone(), value.clone()))
                .collect();
            group["leave"] = Value::Object(filtered);
        }
        let deps: Vec<Value> = departments
            .iter()
            .filter(|department| {
                keys.departments.contains(&department.old_id)
                    || prepared.data.people.iter().any(|person| {
                        keys.people
                            .contains(&field_str(person, "engagement_id").unwrap_or_default())
                            && field_opt_str(person, "department_id").as_deref()
                                == Some(department.old_id.as_str())
                    })
                    || prepared.data.positions.iter().any(|position| {
                        keys.positions
                            .contains(&field_str(position, "id").unwrap_or_default())
                            && field_opt_str(position, "department_id").as_deref()
                                == Some(department.old_id.as_str())
                    })
            })
            .map(|department| {
                serde_json::json!({
                    "oldId": department.old_id,
                    "branchId": department.branch_id,
                    "changeId": department.new_id,
                })
            })
            .collect();
        let item_keys: Vec<String> = group_items.iter().map(draft_key).collect();
        let request_id = format!(
            "draft-request-{}",
            hash_prefix(&serde_json::json!([id, item_keys]))
        );
        let baseline = serde_json::json!({
            "snapshot": snapshot(&prepared.data, &group),
            "rules": policies_and_leave(ports, actor, &group, &prepared.data).await?.to_value(),
        });
        let state = if deps.is_empty() {
            "scheduled"
        } else {
            "waiting_dependency"
        };
        ports
            .store
            .insert_group_request(GroupRow {
                actor,
                draft_id: id,
                request_id: &request_id,
                item_keys_json: &json_string(&Value::Array(
                    item_keys
                        .iter()
                        .map(|key| Value::String(key.clone()))
                        .collect(),
                )),
                definition_json: &json_string(&group),
                baseline_json: &json_string(&baseline),
                dependencies_json: &json_string(&Value::Array(deps)),
                state,
                saved_actor_json: &saved_actor,
                effective_at,
                now_ms,
            })
            .await?;
        for entity in &keys.people {
            ports
                .store
                .reserve_entity(actor, "person", entity, &request_id, now_ms)
                .await?;
        }
        for entity in &keys.positions {
            ports
                .store
                .reserve_entity(actor, "position", entity, &request_id, now_ms)
                .await?;
        }
    }
    ports
        .store
        .commit_submit(actor, id, version, key, &payload, now_ms)
        .await
}

/// Retained `continue` action of `api()`.
pub async fn continue_draft(
    ports: &DraftPorts,
    actor: &DraftActor,
    id: &str,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    let current = get_draft(ports, actor, Some(id)).await?;
    let draft = current.get("draft").cloned().unwrap_or(Value::Null);
    if draft.get("state").and_then(Value::as_str) != Some("submitted") {
        return Err(changed(
            "Only confirmed drafts can be continued.".to_owned(),
        ));
    }
    let requests = current
        .get("requests")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut unresolved: BTreeSet<String> = BTreeSet::new();
    for request in requests
        .iter()
        .filter(|row| row.get("state").and_then(Value::as_str) == Some("needs_review"))
    {
        if let Some(keys) = request.get("item_keys").and_then(Value::as_array) {
            for key in keys {
                if let Some(text) = key.as_str() {
                    unresolved.insert(text.to_owned());
                }
            }
        }
    }
    if unresolved.is_empty() {
        return Err(changed("There are no changes needing review.".to_owned()));
    }
    let opened = open_draft(ports, actor, now_ms).await?;
    let opened_draft = opened.get("draft").cloned().unwrap_or(Value::Null);
    let opened_items = opened_draft
        .get("definition")
        .and_then(|definition| definition.get("items"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !opened_items.is_empty() {
        return Err(changed(
            "Finish or discard your existing draft first.".to_owned(),
        ));
    }
    let definition = draft.get("definition").cloned().unwrap_or(Value::Null);
    let mut mappings: Vec<Mapping> = Vec::new();
    for request in requests
        .iter()
        .filter(|row| row.get("state").and_then(Value::as_str) == Some("applied"))
    {
        let Some(change_id) = request.get("change_id").and_then(Value::as_str) else {
            continue;
        };
        let request_keys: Vec<String> = request
            .get("item_keys")
            .and_then(Value::as_array)
            .map(|keys| {
                keys.iter()
                    .filter_map(|key| key.as_str().map(ToOwned::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let item = definition_items(&definition)
            .into_iter()
            .find(|item| request_keys.contains(&draft_key(item)));
        let Some(item) = item else {
            continue;
        };
        let Some(new_id) = ports
            .store
            .applied_mapping(&actor.company_id, change_id)
            .await?
        else {
            continue;
        };
        if let Some(branch_id) = field_opt_str(&item, "branchId") {
            mappings.push(Mapping {
                old_id: field_str(&item, "id").unwrap_or_default(),
                new_id,
                branch_id,
            });
        }
    }
    let filtered: Vec<Value> = definition_items(&definition)
        .into_iter()
        .filter(|item| unresolved.contains(&draft_key(item)))
        .collect();
    let remapped = {
        let mut copy = definition.clone();
        copy["items"] = Value::Array(filtered);
        copy["managers"] = serde_json::json!({});
        copy["leave"] = serde_json::json!({});
        copy["effectiveAt"] = serde_json::json!(now_ms + 3_600_000);
        remap_definition(&copy, &mappings)
    };
    let opened_id = field_str(&opened_draft, "id").unwrap_or_default();
    let opened_version = super::domain::field_i64(&opened_draft, "version").unwrap_or(0);
    save_draft(
        ports,
        actor,
        SaveInput {
            id: &opened_id,
            expected_version: opened_version,
            definition: &remapped,
            discard: false,
            rebase: false,
            now_ms,
        },
    )
    .await
}

/// Retained `api(actor, path, body, key)` dispatch. `body: None`
/// mirrors the retained falsy-body read (`app.get(actor, path[0])`).
pub async fn api(
    ports: &DraftPorts,
    actor: &DraftActor,
    path: &[String],
    body: Option<&Value>,
    key: &str,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    let Some(body) = body else {
        return get_draft(ports, actor, path.first().map(String::as_str)).await;
    };
    if path.is_empty() {
        return open_draft(ports, actor, now_ms).await;
    }
    let id = path[0].clone();
    match path.get(1).map(String::as_str) {
        Some("save" | "discard" | "rebase") => {
            let action = path[1].clone();
            let (version, definition) = super::domain::save_body(body)?;
            save_draft(
                ports,
                actor,
                SaveInput {
                    id: &id,
                    expected_version: version,
                    definition: &definition,
                    discard: action == "discard",
                    rebase: action == "rebase",
                    now_ms,
                },
            )
            .await
        }
        Some("preview") => {
            let version = super::domain::expected_version(body)?;
            preview_draft(ports, actor, &id, version, now_ms).await
        }
        Some("submit") => {
            let (version, token) = super::domain::submit_body(body)?;
            submit_draft(ports, actor, &id, version, &token, key, now_ms).await
        }
        Some("continue") => continue_draft(ports, actor, &id, now_ms).await,
        _ => Err(not_found("NOT_FOUND", "Draft action not found.")),
    }
}

#[cfg(test)]
mod tests {
    use super::super::domain::{AccessData, DraftActor};
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeStore {
        draft: Mutex<Option<StoredDraft>>,
        requests: Mutex<Vec<RequestRow>>,
        submitted: Mutex<Option<Value>>,
        group_inserts: Mutex<usize>,
    }

    impl DraftStore for FakeStore {
        fn draft_read<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _id: Option<&'a str>,
        ) -> DraftFuture<'a, Option<StoredDraft>> {
            Box::pin(async move { Ok(self.draft.lock().unwrap().clone()) })
        }
        fn requests<'a>(&'a self, _draft_id: &'a str) -> DraftFuture<'a, Vec<RequestRow>> {
            Box::pin(async move { Ok(self.requests.lock().unwrap().clone()) })
        }
        fn recent<'a>(&'a self, _actor: &'a DraftActor) -> DraftFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn open_draft<'a>(
            &'a self,
            actor: &'a DraftActor,
            id: &'a str,
            definition_json: &'a str,
            now_ms: i64,
        ) -> DraftFuture<'a, ()> {
            let definition: Value = serde_json::from_str(definition_json).unwrap();
            let mut slot = self.draft.lock().unwrap();
            if slot.is_none() {
                *slot = Some(StoredDraft {
                    id: id.to_owned(),
                    company_id: actor.company_id.clone(),
                    owner_id: actor.user_id.clone(),
                    state: "draft".into(),
                    version: 1,
                    definition,
                    base_snapshot: json!({}),
                    created_at: now_ms,
                    updated_at: now_ms,
                });
            }
            Box::pin(async move { Ok(()) })
        }
        fn save_draft<'a>(&'a self, row: SaveRow<'a>) -> DraftFuture<'a, Option<StoredDraft>> {
            let SaveRow {
                version,
                definition_json,
                base_json,
                discard,
                now_ms,
                ..
            } = row;
            let definition: Value = serde_json::from_str(definition_json).unwrap();
            let base_snapshot: Value = serde_json::from_str(base_json).unwrap();
            let mut slot = self.draft.lock().unwrap();
            let Some(draft) = slot.as_mut() else {
                return Box::pin(async move { Ok(None) });
            };
            if draft.version != version {
                return Box::pin(async move { Ok(None) });
            }
            draft.definition = definition;
            draft.base_snapshot = base_snapshot;
            draft.version += 1;
            draft.updated_at = now_ms;
            if discard {
                draft.state = "discarded".into();
            }
            let out = draft.clone();
            Box::pin(async move { Ok(Some(out)) })
        }
        fn policy_facts<'a>(&'a self, _company_id: &'a str) -> DraftFuture<'a, RuleFacts> {
            Box::pin(async move { Ok(RuleFacts::default()) })
        }
        fn lifecycle_cases<'a>(&'a self, _company_id: &'a str) -> DraftFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn pending_positions<'a>(&'a self, _company_id: &'a str) -> DraftFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn reservations<'a>(
            &'a self,
            _company_id: &'a str,
        ) -> DraftFuture<'a, Vec<(String, String)>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn has_leave_default<'a>(
            &'a self,
            _company_id: &'a str,
            _level_id: Option<&'a str>,
        ) -> DraftFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn insert_department_request<'a>(&'a self, _row: DeptRow<'a>) -> DraftFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn insert_group_request<'a>(&'a self, _row: GroupRow<'a>) -> DraftFuture<'a, ()> {
            *self.group_inserts.lock().unwrap() += 1;
            Box::pin(async move { Ok(()) })
        }
        fn reserve_entity<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _kind: &'a str,
            _entity_id: &'a str,
            _request_id: &'a str,
            _now_ms: i64,
        ) -> DraftFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn replay_submit<'a>(
            &'a self,
            _key: &'a str,
            _draft_id: &'a str,
            _payload: &'a Value,
        ) -> DraftFuture<'a, Option<Value>> {
            let value = self.submitted.lock().unwrap().clone();
            Box::pin(async move { Ok(value) })
        }
        fn commit_submit<'a>(
            &'a self,
            _actor: &'a DraftActor,
            draft_id: &'a str,
            version: i64,
            _key: &'a str,
            _payload: &'a Value,
            _now_ms: i64,
        ) -> DraftFuture<'a, Value> {
            let result = json!({"id": draft_id, "version": version + 1, "state": "submitted"});
            *self.submitted.lock().unwrap() = Some(result.clone());
            Box::pin(async move { Ok(result) })
        }
        fn applied_mapping<'a>(
            &'a self,
            _company_id: &'a str,
            _change_id: &'a str,
        ) -> DraftFuture<'a, Option<String>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct FakeData(AccessData);
    impl OrgDataPort for FakeData {
        fn data<'a>(&'a self, _actor: &'a DraftActor, _now_ms: i64) -> DraftFuture<'a, AccessData> {
            let value = self.0.clone();
            Box::pin(async move { Ok(value) })
        }
        fn local_date<'a>(
            &'a self,
            effective_at: i64,
            _timezone: &'a str,
        ) -> DraftFuture<'a, String> {
            Box::pin(async move { Ok(super::super::domain::utc_date_of_ms(effective_at)) })
        }
    }

    struct FakeRelocation;
    impl RelocationPort for FakeRelocation {
        fn preview<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _input: &'a Value,
        ) -> DraftFuture<'a, RelocationPreview> {
            Box::pin(async move {
                Ok(RelocationPreview {
                    impact: json!({}),
                    preview_snapshot: "snap".into(),
                    source_branch_id: Some("br-1".into()),
                    destination_branch_id: Some("br-2".into()),
                })
            })
        }
        fn save_department<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _input: &'a Value,
            _key: &'a str,
        ) -> DraftFuture<'a, String> {
            Box::pin(async move { Ok("change-1".to_owned()) })
        }
    }

    struct FakeGpo;
    impl GpoPort for FakeGpo {
        fn rules<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _company_id: &'a str,
        ) -> DraftFuture<'a, Vec<GpoRule>> {
            Box::pin(async move { Ok(vec![]) })
        }
    }

    struct FakeCancel;
    impl CancelLegacyPort for FakeCancel {
        fn cancel<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _case_id: &'a str,
            _version: i64,
            _key: &'a str,
        ) -> DraftFuture<'a, Value> {
            Box::pin(async move { Ok(json!({})) })
        }
    }

    struct FakeRecommendation;
    impl RecommendationPort for FakeRecommendation {
        fn count<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _definition: &'a Value,
            _person: &'a Value,
            _prior: &'a Value,
            _accept_leave: bool,
            _now_ms: i64,
        ) -> DraftFuture<'a, usize> {
            Box::pin(async move { Ok(0) })
        }
    }

    fn ports(store: Arc<FakeStore>) -> DraftPorts {
        DraftPorts {
            store: store.clone(),
            data: Arc::new(FakeData(AccessData {
                people: vec![
                    json!({
                        "engagement_id": "eng-1", "person_id": "per-1", "position_id": "pos-1",
                        "branch_id": "br-1", "department_id": "dep-1", "level_id": "lvl-2",
                        "level_number": 2, "manager_person_id": "per-2", "job_title": "Staff",
                        "company_id": "acme-co", "status": "active", "person_status": "active",
                        "legal_name": "Person One", "start_date": "2026-01-01", "end_date": null,
                        "email": "p@example.test",
                    }),
                    json!({
                        "engagement_id": "eng-2", "person_id": "per-2", "position_id": "pos-2",
                        "branch_id": "br-1", "department_id": "dep-1", "level_id": "lvl-1",
                        "level_number": 1, "manager_person_id": null, "job_title": "Lead",
                        "company_id": "acme-co", "status": "active", "person_status": "active",
                        "legal_name": "Manager One", "start_date": "2026-01-01", "end_date": null,
                        "email": "m@example.test",
                    }),
                ],
                positions: vec![
                    json!({"id": "pos-1", "branch_id": "br-1", "department_id": "dep-1", "level_id": "lvl-2", "level_number": 2, "reports_to_position_id": "pos-2", "title": "Old", "active": 1, "company_id": "acme-co", "is_ceo": 0}),
                    json!({"id": "pos-2", "branch_id": "br-1", "department_id": "dep-1", "level_id": "lvl-1", "level_number": 1, "reports_to_position_id": null, "title": "New", "active": 1, "company_id": "acme-co", "is_ceo": 0}),
                    json!({"id": "pos-3", "branch_id": "br-1", "department_id": "dep-1", "level_id": "lvl-2", "level_number": 2, "reports_to_position_id": "pos-2", "title": "Peer", "active": 1, "company_id": "acme-co", "is_ceo": 0}),
                ],
                nodes: vec![
                    json!({"id": "br-1", "kind": "branch", "display_name": "HQ", "branch_id": null, "status": "active", "hierarchy_revision": 1, "slug": "hq"}),
                    json!({"id": "dep-1", "kind": "department", "display_name": "Ops", "branch_id": "br-1", "status": "active", "hierarchy_revision": 1, "slug": "ops"}),
                ],
                levels: vec![
                    json!({"id": "lvl-1", "name": "CEO", "level_number": 1}),
                    json!({"id": "lvl-2", "name": "Staff", "level_number": 2}),
                ],
            })),
            relocation: Arc::new(FakeRelocation),
            gpo: Arc::new(FakeGpo),
            cancel_legacy: Arc::new(FakeCancel),
            recommendation: Arc::new(FakeRecommendation),
        }
    }

    fn actor() -> DraftActor {
        DraftActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            assignment_id: "assign-1".into(),
            permissions: vec!["people.manage".into(), "organization.manage".into()],
            branch_id: None,
            department_id: None,
            scope_kind: "holding".into(),
            assignment_scope: "holding".into(),
            holding_id: "holding-1".into(),
        }
    }

    #[tokio::test]
    async fn open_save_preview_submit_round_trips_through_ports() {
        let store = Arc::new(FakeStore::default());
        let ports = ports(store.clone());
        let now = 1_800_000_000_000;
        let opened = open_draft(&ports, &actor(), now).await.unwrap();
        let draft_id = opened["draft"]["id"].as_str().unwrap().to_owned();
        let definition = json!({
            "items": [{"kind": "person", "id": "eng-1", "parked": false, "positionId": "pos-3"}],
            "reason": "Move staff to new team",
            "effectiveAt": now + 3_600_000,
            "timezone": "Asia/Bangkok",
            "managers": {},
            "leave": {},
        });
        let saved = save_draft(
            &ports,
            &actor(),
            SaveInput {
                id: &draft_id,
                expected_version: 1,
                definition: &definition,
                discard: false,
                rebase: false,
                now_ms: now,
            },
        )
        .await
        .unwrap();
        assert_eq!(saved["draft"]["version"], 2);
        // Stale version is refused with the retained code.
        let error = save_draft(
            &ports,
            &actor(),
            SaveInput {
                id: &draft_id,
                expected_version: 1,
                definition: &definition,
                discard: false,
                rebase: false,
                now_ms: now,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "DRAFT_VERSION_CHANGED");
        let preview = preview_draft(&ports, &actor(), &draft_id, 2, now)
            .await
            .unwrap();
        let token = preview["token"].as_str().unwrap().to_owned();
        let submitted = submit_draft(&ports, &actor(), &draft_id, 2, &token, "key-0001", now)
            .await
            .unwrap();
        assert_eq!(submitted["state"], "submitted");
        assert_eq!(submitted["version"], 3);
        assert_eq!(*store.group_inserts.lock().unwrap(), 1);
        // Replay returns the prior result without re-running.
        let replayed = submit_draft(&ports, &actor(), &draft_id, 2, &token, "key-0001", now)
            .await
            .unwrap();
        assert_eq!(replayed["version"], 3);
    }
}
