//! Pure DTOs, schema gates and decision order for the people
//! lifecycle case family (`previewLifecycle` / `saveLifecycle`,
//! placement batch, preparation-task completion; retained
//! application `application/people-lifecycle.ts` +
//! `application/people-placement-batch.ts`, schemas
//! `lib/people-lifecycle.ts` + `domain/people-placement-batch.ts`).
//! No I/O here. Packages, position bind and request-access stay
//! TS-only (IAM command envelope ports); see the lane report.

use crate::adapters::native_r3_people_lifecycle_writes::{
    LifecycleActor, invalid, permission_required, unavailable, valid_commit_key, valid_iso_date,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Retained `visible(actor, row)` scope filter (same definition
/// as the landed writes slice, which does not re-export it).
pub fn visible(
    actor: &LifecycleActor,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> bool {
    actor
        .branch_id
        .as_ref()
        .is_none_or(|branch| branch_id == Some(branch.as_str()))
        && actor
            .department_id
            .as_ref()
            .is_none_or(|department| department_id == Some(department.as_str()))
}

pub fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub const OP_DRAFT: &str = "people.lifecycle.draft";
pub const OP_SUBMIT: &str = "people.lifecycle.submit";
pub const OP_BATCH_SUBMIT: &str = "people.lifecycle.batch.submit";
pub const MAX_BODY: usize = 64 * 1024;

pub fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// Retained `fail(message)` default: 409 `PEOPLE_CHANGED`.
pub fn changed(message: &'static str) -> BusinessError {
    err(FailureKind::Conflict, "PEOPLE_CHANGED", message)
}

/// Dynamic retained messages (joined blockers) need a leaked
/// `&'static str` for `BusinessError` (overtime-slice precedent).
pub fn dyn_message(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn validation(message: &'static str) -> BusinessError {
    invalid("VALIDATION_FAILED", message)
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn quoted_opt(value: &Option<String>) -> String {
    match value {
        Some(text) => quoted(text),
        None => "null".to_owned(),
    }
}

fn int_value(value: &Value) -> Option<i64> {
    if value.is_i64() || value.is_u64() {
        value.as_i64()
    } else {
        None
    }
}

fn positive(value: &Value) -> Option<i64> {
    int_value(value).filter(|n| *n > 0)
}

fn nonnegative(value: &Value) -> Option<i64> {
    int_value(value).filter(|n| *n >= 0)
}

/// Zod `id` bound (`min(1).max(180)`), counted in chars (retained
/// zod counts UTF-16 units; see lane-report caveat).
fn bounded_id(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    if (1..=180).contains(&text.chars().count()) {
        Some(text.to_owned())
    } else {
        None
    }
}

/// Retained `readable(actor)` gate (preview).
pub fn require_readable(actor: &LifecycleActor) -> Result<(), BusinessError> {
    if actor.has("people.manage") || actor.has("iam.read") || actor.has("organization.manage") {
        Ok(())
    } else {
        Err(err(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "People access is unavailable for this role.",
        ))
    }
}

/// Retained `authorize(actor, "people.manage")` (save).
pub fn require_people_manage(actor: &LifecycleActor) -> Result<(), BusinessError> {
    if actor.has("people.manage") {
        Ok(())
    } else {
        Err(permission_required())
    }
}

/// Retained batch `authority(actor)`: `people.manage`, then
/// `organization.manage`, then Company workspace. The retained
/// holding-scope assertion has no thin-header equivalent (see the
/// lane report); the branch/department absence is its proxy here.
pub fn require_batch_authority(actor: &LifecycleActor) -> Result<(), BusinessError> {
    require_people_manage(actor)?;
    if !actor.has("organization.manage") {
        return Err(permission_required());
    }
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(err(
            FailureKind::Forbidden,
            "COMPANY_AUTHORITY_REQUIRED",
            "Open the Company workspace with HR authority to move employees.",
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClearanceOwners {
    pub equipment: Option<String>,
    pub payroll: Option<String>,
    pub finance: Option<String>,
}

/// Parsed `lifecycleInput` (non-strict zod; defaults materialized
/// exactly as retained, unknown keys stripped).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LifecycleInput {
    pub id: Option<String>,
    pub expected_version: i64,
    pub kind: String,
    pub person_id: String,
    pub engagement_id: String,
    pub position_id: Option<String>,
    pub manager_person_id: Option<String>,
    pub accept_recommended_pay: bool,
    pub accept_recommended_leave: bool,
    pub effective_at: i64,
    pub departure_reason: String,
    pub timezone: String,
    pub clearance_owners: ClearanceOwners,
    pub last_working_date: Option<String>,
    pub reason: String,
}

impl LifecycleInput {
    pub fn incoming(&self) -> bool {
        self.kind == "onboarding" || self.kind == "transfer"
    }
    pub fn outgoing(&self) -> bool {
        self.kind == "offboarding" || self.kind == "suspend"
    }
}

fn lifecycle_validation() -> BusinessError {
    validation("Use the exact lifecycle fields with valid values.")
}

fn valid_timezone(value: &str) -> bool {
    // Retained zod refines through `Intl.DateTimeFormat`; no tz
    // database is linked here, so the shape bound is enforced and
    // the value is only stored in the case definition (see report).
    !value.is_empty()
        && value.chars().count() <= 80
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/'))
}

fn nullable_id_or(
    object: &serde_json::Map<String, Value>,
    key: &str,
    fallback: fn() -> Result<Option<String>, BusinessError>,
    fail: fn() -> BusinessError,
) -> Result<Option<String>, BusinessError> {
    match object.get(key) {
        None => fallback(),
        Some(Value::Null) => Ok(None),
        Some(value) => bounded_id(value).map(Some).ok_or_else(fail),
    }
}

/// `lifecycleInput` parse (non-strict, retained parity).
pub fn parse_lifecycle_input(body: &Value) -> Result<LifecycleInput, BusinessError> {
    let object = body.as_object().ok_or_else(lifecycle_validation)?;
    let id = match object.get("id") {
        None => None,
        Some(value) => Some(bounded_id(value).ok_or_else(lifecycle_validation)?),
    };
    let expected_version = object
        .get("expectedVersion")
        .and_then(nonnegative)
        .ok_or_else(lifecycle_validation)?;
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .filter(|k| matches!(*k, "onboarding" | "transfer" | "offboarding" | "suspend"))
        .ok_or_else(lifecycle_validation)?
        .to_owned();
    let person_id = object
        .get("personId")
        .and_then(bounded_id)
        .ok_or_else(lifecycle_validation)?;
    let engagement_id = object
        .get("engagementId")
        .and_then(bounded_id)
        .ok_or_else(lifecycle_validation)?;
    let position_id = match object.get("positionId") {
        Some(Value::Null) => None,
        Some(value) => Some(bounded_id(value).ok_or_else(lifecycle_validation)?),
        None => return Err(lifecycle_validation()),
    };
    let manager_person_id =
        nullable_id_or(object, "managerPersonId", || Ok(None), lifecycle_validation)?;
    let flag = |key: &str| -> Result<bool, BusinessError> {
        match object.get(key) {
            None => Ok(false),
            Some(value) => value.as_bool().ok_or_else(lifecycle_validation),
        }
    };
    let accept_recommended_pay = flag("acceptRecommendedPay")?;
    let accept_recommended_leave = flag("acceptRecommendedLeave")?;
    let effective_at = object
        .get("effectiveAt")
        .and_then(positive)
        .ok_or_else(lifecycle_validation)?;
    let departure_reason = match object.get("departureReason") {
        None => "other".to_owned(),
        Some(value) => value
            .as_str()
            .filter(|v| matches!(*v, "retirement" | "other"))
            .ok_or_else(lifecycle_validation)?
            .to_owned(),
    };
    let timezone = match object.get("timezone") {
        None => "Asia/Bangkok".to_owned(),
        Some(value) => value
            .as_str()
            .filter(|v| valid_timezone(v))
            .ok_or_else(lifecycle_validation)?
            .to_owned(),
    };
    let clearance_owners = match object.get("clearanceOwners") {
        None => ClearanceOwners {
            equipment: None,
            payroll: None,
            finance: None,
        },
        Some(value) => {
            let owners = value.as_object().ok_or_else(lifecycle_validation)?;
            let pick = |key: &str| -> Result<Option<String>, BusinessError> {
                nullable_id_or(owners, key, || Ok(None), lifecycle_validation)
            };
            ClearanceOwners {
                equipment: pick("equipment")?,
                payroll: pick("payroll")?,
                finance: pick("finance")?,
            }
        }
    };
    let last_working_date = match object.get("lastWorkingDate") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|v| valid_iso_date(v))
                .ok_or_else(lifecycle_validation)?
                .to_owned(),
        ),
    };
    let reason = {
        let raw = object
            .get("reason")
            .and_then(Value::as_str)
            .ok_or_else(lifecycle_validation)?;
        let trimmed = raw.trim();
        if !(3..=1000).contains(&trimmed.chars().count()) {
            return Err(lifecycle_validation());
        }
        trimmed.to_owned()
    };
    Ok(LifecycleInput {
        id,
        expected_version,
        kind,
        person_id,
        engagement_id,
        position_id,
        manager_person_id,
        accept_recommended_pay,
        accept_recommended_leave,
        effective_at,
        departure_reason,
        timezone,
        clearance_owners,
        last_working_date,
        reason,
    })
}

/// Canonical parsed-input JSON in zod schema order (retained
/// `JSON.stringify(input)` for the definition bind and digests).
pub fn lifecycle_input_json(input: &LifecycleInput) -> String {
    let mut out = String::from("{");
    if let Some(id) = &input.id {
        out.push_str(&format!("\"id\":{},", quoted(id)));
    }
    out.push_str(&format!(
        "\"expectedVersion\":{},\"kind\":{},\"personId\":{},\"engagementId\":{},\"positionId\":{},\"managerPersonId\":{},\"acceptRecommendedPay\":{},\"acceptRecommendedLeave\":{},\"effectiveAt\":{},\"departureReason\":{},\"timezone\":{},\"clearanceOwners\":{{\"equipment\":{},\"payroll\":{},\"finance\":{}}},\"lastWorkingDate\":{},\"reason\":{}}}",
        input.expected_version,
        quoted(&input.kind),
        quoted(&input.person_id),
        quoted(&input.engagement_id),
        quoted_opt(&input.position_id),
        quoted_opt(&input.manager_person_id),
        input.accept_recommended_pay,
        input.accept_recommended_leave,
        input.effective_at,
        quoted(&input.departure_reason),
        quoted(&input.timezone),
        quoted_opt(&input.clearance_owners.equipment),
        quoted_opt(&input.clearance_owners.payroll),
        quoted_opt(&input.clearance_owners.finance),
        quoted_opt(&input.last_working_date),
        quoted(&input.reason),
    ));
    out
}

/// Retained `company(actor)` gate (outgoing saves).
pub fn require_company(actor: &LifecycleActor) -> Result<(), BusinessError> {
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        Err(err(
            FailureKind::Forbidden,
            "COMPANY_SCOPE_REQUIRED",
            "Choose the Company workspace to prepare shared access.",
        ))
    } else {
        Ok(())
    }
}

/// `people_payroll_rd_lifecycle_engagement_person` projection
/// (retained `SELECT e.*,p.legal_name,p.user_id,p.status
/// person_status`; only consumed columns are projected).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EngagementRow {
    pub id: String,
    pub person_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub worker_type: String,
    pub employment_type: String,
    pub status: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub manager_person_id: Option<String>,
    pub job_title: String,
    pub currency: String,
    pub version: i64,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub pay_group_id: Option<String>,
    pub level_id: Option<String>,
    pub position_id: Option<String>,
    pub legal_name: String,
    pub user_id: Option<String>,
    pub person_status: String,
}

impl EngagementRow {
    /// Retained row JSON for the preview digest (consumed-column
    /// projection in a fixed order; see lane-report caveat).
    pub fn json(&self) -> String {
        format!(
            "{{\"id\":{},\"person_id\":{},\"company_id\":{},\"branch_id\":{},\"department_id\":{},\"worker_type\":{},\"employment_type\":{},\"status\":{},\"start_date\":{},\"end_date\":{},\"manager_person_id\":{},\"job_title\":{},\"currency\":{},\"version\":{},\"created_by\":{},\"created_at\":{},\"updated_at\":{},\"pay_group_id\":{},\"level_id\":{},\"position_id\":{},\"legal_name\":{},\"user_id\":{},\"person_status\":{}}}",
            quoted(&self.id),
            quoted(&self.person_id),
            quoted(&self.company_id),
            quoted_opt(&self.branch_id),
            quoted_opt(&self.department_id),
            quoted(&self.worker_type),
            quoted(&self.employment_type),
            quoted(&self.status),
            quoted(&self.start_date),
            quoted_opt(&self.end_date),
            quoted_opt(&self.manager_person_id),
            quoted(&self.job_title),
            quoted(&self.currency),
            self.version,
            quoted(&self.created_by),
            self.created_at,
            self.updated_at,
            quoted_opt(&self.pay_group_id),
            quoted_opt(&self.level_id),
            quoted_opt(&self.position_id),
            quoted(&self.legal_name),
            quoted_opt(&self.user_id),
            quoted(&self.person_status),
        )
    }
}

/// `people_payroll_rd_org_position_package_by_position` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewPositionRow {
    pub id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub level_id: String,
    pub package_id: Option<String>,
    pub revision: Option<i64>,
}

impl PreviewPositionRow {
    pub fn json(&self) -> String {
        format!(
            "{{\"id\":{},\"branch_id\":{},\"department_id\":{},\"level_id\":{},\"package_id\":{},\"revision\":{}}}",
            quoted(&self.id),
            quoted_opt(&self.branch_id),
            quoted_opt(&self.department_id),
            quoted(&self.level_id),
            quoted_opt(&self.package_id),
            match self.revision {
                Some(n) => n.to_string(),
                None => "null".to_owned(),
            },
        )
    }
    pub fn placement_json(&self) -> String {
        format!(
            "{{\"id\":{},\"branch_id\":{},\"department_id\":{},\"level_id\":{}}}",
            quoted(&self.id),
            quoted_opt(&self.branch_id),
            quoted_opt(&self.department_id),
            quoted(&self.level_id),
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecommendedPay {
    pub currency: String,
    pub monthly_amount_minor: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecommendedLeave {
    pub level_name: String,
    pub annual_days: Option<String>,
    pub sick_days: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OldGrant {
    pub id: String,
    pub role: String,
    pub source: String,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegacyCaseRow {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub kind: String,
    pub effective_at: i64,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LegacySupersede {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub kind: String,
    #[serde(rename = "effectiveAt")]
    pub effective_at: i64,
}

impl LegacySupersede {
    pub fn json(&self) -> String {
        format!(
            "{{\"id\":{},\"version\":{},\"status\":{},\"kind\":{},\"effectiveAt\":{}}}",
            quoted(&self.id),
            self.version,
            quoted(&self.status),
            quoted(&self.kind),
            self.effective_at,
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CurrentCase {
    pub workflow: Option<String>,
    pub status: String,
    pub person_id: String,
    pub kind: String,
    pub engagement_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Binding {
    pub package_id: String,
    pub revision: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SavePosition {
    pub level_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Stored settings `definition` projection (retained
/// `readSaveLifecycleSettings` returns the parsed definition).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SettingsDef {
    pub it_assignee_id: Option<String>,
    pub onboarding_tasks: Option<Vec<String>>,
    pub offboarding_tasks: Option<Vec<String>>,
}

/// Consumed fields of a stored `AccessPackageDefinition` JSON text.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PackageDef {
    pub account: Option<String>,
    pub connection_id: Option<String>,
    pub grant_role_ids: Vec<String>,
    pub tasks: Vec<(String, String)>,
    pub directory_group_ids: Vec<String>,
    pub windows_policies: Vec<WinPolicy>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WinPolicy {
    pub name: String,
    pub target_ou: String,
    pub computer_target: Option<String>,
}

fn string_list(value: Option<&Value>) -> Result<Vec<String>, BusinessError> {
    match value {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(item.as_str().ok_or_else(unavailable)?.to_owned());
            }
            Ok(out)
        }
        Some(_) => Err(unavailable()),
    }
}

/// Lenient consumed-field parse of a stored package definition;
/// malformed stored JSON fails closed (503).
pub fn parse_package_def(raw: &str) -> Result<PackageDef, BusinessError> {
    let value: Value = serde_json::from_str(raw).map_err(|_| unavailable())?;
    let object = value.as_object().ok_or_else(unavailable)?;
    let mut grants = Vec::new();
    if let Some(Value::Array(items)) = object.get("grants") {
        for item in items {
            grants.push(
                item.get("roleId")
                    .and_then(Value::as_str)
                    .ok_or_else(unavailable)?
                    .to_owned(),
            );
        }
    } else if object.get("grants").is_some_and(|v| !v.is_null()) {
        return Err(unavailable());
    }
    let mut tasks = Vec::new();
    if let Some(Value::Array(items)) = object.get("tasks") {
        for item in items {
            tasks.push((
                item.get("kind")
                    .and_then(Value::as_str)
                    .ok_or_else(unavailable)?
                    .to_owned(),
                item.get("label")
                    .and_then(Value::as_str)
                    .ok_or_else(unavailable)?
                    .to_owned(),
            ));
        }
    }
    let mut policies = Vec::new();
    if let Some(Value::Array(items)) = object.get("windowsPolicies") {
        for item in items {
            policies.push(WinPolicy {
                name: item
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(unavailable)?
                    .to_owned(),
                target_ou: item
                    .get("targetOu")
                    .and_then(Value::as_str)
                    .ok_or_else(unavailable)?
                    .to_owned(),
                computer_target: match item.get("computerTarget") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(v.as_str().ok_or_else(unavailable)?.to_owned()),
                },
            });
        }
    }
    Ok(PackageDef {
        account: match object.get("account") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_str().ok_or_else(unavailable)?.to_owned()),
        },
        connection_id: match object.get("connectionId") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_str().ok_or_else(unavailable)?.to_owned()),
        },
        grant_role_ids: grants,
        tasks,
        directory_group_ids: string_list(object.get("directoryGroupIds"))?,
        windows_policies: policies,
    })
}

/// Parse a stored settings definition; absent fields stay `None`
/// so retained `??` defaults apply at the call site.
pub fn parse_settings_def(raw: &str) -> Result<SettingsDef, BusinessError> {
    let value: Value = serde_json::from_str(raw).map_err(|_| unavailable())?;
    let object = value.as_object().ok_or_else(unavailable)?;
    let tasks = |key: &str| -> Result<Option<Vec<String>>, BusinessError> {
        match object.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Array(_)) => Ok(Some(string_list(object.get(key))?)),
            Some(_) => Err(unavailable()),
        }
    };
    Ok(SettingsDef {
        it_assignee_id: match object.get("itAssigneeId") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_str().ok_or_else(unavailable)?.to_owned()),
        },
        onboarding_tasks: tasks("onboardingTasks")?,
        offboarding_tasks: tasks("offboardingTasks")?,
    })
}

/// Retained `engagement(actor, input)` resolution.
pub fn evaluate_engagement(
    actor: &LifecycleActor,
    row: Option<EngagementRow>,
) -> Result<EngagementRow, BusinessError> {
    match row {
        Some(row)
            if visible(
                actor,
                row.branch_id.as_deref(),
                row.department_id.as_deref(),
            ) =>
        {
            Ok(row)
        }
        _ => Err(err(
            FailureKind::NotFound,
            "ENGAGEMENT_NOT_FOUND",
            "Choose an engagement in your workspace.",
        )),
    }
}

/// Retained `legacyCaseForPlacement` checks in order.
pub fn evaluate_legacy(
    actor: &LifecycleActor,
    row: Option<LegacyCaseRow>,
    now_ms: i64,
) -> Result<Option<LegacySupersede>, BusinessError> {
    let Some(row) = row else {
        return Ok(None);
    };
    if !visible(
        actor,
        row.branch_id.as_deref(),
        row.department_id.as_deref(),
    ) {
        return Err(err(
            FailureKind::Forbidden,
            "LEGACY_CASE_SCOPE",
            "This person's existing case is outside your workspace.",
        ));
    }
    if row.kind != "onboarding" && row.kind != "transfer" {
        return Err(changed(
            "Cancel the existing departure or suspension through its own case before placing this person.",
        ));
    }
    if row.status == "scheduled" && row.effective_at <= now_ms {
        return Err(changed(
            "This existing access case has reached its effective time. Refresh after it completes.",
        ));
    }
    Ok(Some(LegacySupersede {
        id: row.id,
        version: row.version,
        status: row.status,
        kind: row.kind,
        effective_at: row.effective_at,
    }))
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Recommendation {
    #[serde(rename = "levelName")]
    pub level_name: Option<String>,
    pub currency: Option<String>,
    #[serde(rename = "monthlyAmountMinor")]
    pub monthly_amount_minor: Option<i64>,
    #[serde(rename = "annualDays")]
    pub annual_days: Option<String>,
    #[serde(rename = "sickDays")]
    pub sick_days: Option<String>,
}

/// Retained `LifecyclePreview` under `{data}` (200), retained key
/// order; `recommendation` is omitted when undefined (outgoing).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct PreviewResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommendation: Option<Recommendation>,
    pub token: String,
    pub ready: bool,
    pub blockers: Vec<String>,
    #[serde(rename = "legacyCaseToSupersede")]
    pub legacy_case_to_supersede: Option<LegacySupersede>,
    pub definition: Option<Value>,
    pub removed: Vec<String>,
    pub added: Vec<String>,
    pub accounts: Vec<String>,
    #[serde(rename = "affectedPositions")]
    pub affected_positions: Vec<String>,
    #[serde(rename = "affectedPeople")]
    pub affected_people: Vec<String>,
    #[serde(rename = "affectedComputers")]
    pub affected_computers: Vec<String>,
}

/// Facts assembled by the application port reads for one preview.
/// `staff_blocker` is the Organization validation message when the
/// composition port rejected the staffing facts (retained catches
/// the BusinessRuleError into blockers); `None` when it passed or
/// the kind is outgoing.
pub struct PreviewFacts {
    pub position: Option<PreviewPositionRow>,
    pub recommended_pay: Option<RecommendedPay>,
    pub recommended_leave: Option<RecommendedLeave>,
    pub revision_raw: Option<String>,
    pub revision_def: Option<PackageDef>,
    pub position_task_done: bool,
    pub staff_blocker: Option<String>,
    pub accounts: Vec<String>,
    pub old: Vec<OldGrant>,
    pub legacy: Option<LegacySupersede>,
}

fn old_json(grant: &OldGrant) -> String {
    format!(
        "{{\"id\":{},\"role\":{},\"source\":{},\"version\":{}}}",
        quoted(&grant.id),
        quoted(&grant.role),
        quoted(&grant.source),
        grant.version,
    )
}

/// Retained preview token digest (`ports.digest`, sha256 hex of
/// the JSON.stringify payload). The placement payload carries the
/// reduced position projection; all other facts ride along.
pub fn preview_token(
    input: &LifecycleInput,
    engagement: &EngagementRow,
    facts: &PreviewFacts,
    placement_only: bool,
) -> String {
    let input_json = lifecycle_input_json(input);
    let payload = if placement_only && input.incoming() {
        let position = match &facts.position {
            Some(row) => row.placement_json(),
            None => "null".to_owned(),
        };
        let legacy = match &facts.legacy {
            Some(row) => row.json(),
            None => "null".to_owned(),
        };
        format!(
            "{{\"input\":{},\"e\":{},\"position\":{},\"placementOnly\":true,\"legacyCaseToSupersede\":{}}}",
            input_json,
            engagement.json(),
            position,
            legacy,
        )
    } else {
        let position = match &facts.position {
            Some(row) => row.json(),
            None => "null".to_owned(),
        };
        let revision = match &facts.revision_raw {
            Some(raw) => format!("{{\"definition\":{raw}}}"),
            None => "null".to_owned(),
        };
        let accounts: Vec<String> = facts.accounts.iter().map(|a| quoted(a)).collect();
        let old: Vec<String> = facts.old.iter().map(old_json).collect();
        format!(
            "{{\"input\":{},\"e\":{},\"position\":{},\"revision\":{},\"accounts\":[{}],\"old\":[{}]}}",
            input_json,
            engagement.json(),
            position,
            revision,
            accounts.join(","),
            old.join(","),
        )
    };
    sha256_hex(&payload)
}

/// Retained blocker assembly (post-reads) and response shaping.
pub fn assemble_preview(
    input: &LifecycleInput,
    engagement: &EngagementRow,
    facts: PreviewFacts,
    placement_only: bool,
) -> PreviewResult {
    let incoming = input.incoming();
    let mut blockers: Vec<String> = Vec::new();
    if input.accept_recommended_pay && facts.recommended_pay.is_none() {
        blockers.push(
            "This Position has no default pay. Review the position before submitting.".into(),
        );
    }
    if input.accept_recommended_leave && facts.recommended_leave.is_none() {
        blockers.push(
            "This Level has no default leave policy. Review People settings before submitting."
                .into(),
        );
    }
    if incoming && !placement_only && facts.revision_raw.is_none() {
        blockers.push("IT has not prepared this position's access package.".into());
    }
    if incoming && !placement_only && facts.revision_raw.is_some() && !facts.position_task_done {
        blockers.push("IT must review the position's updated work requirements.".into());
    }
    if incoming && engagement.status == "ended" {
        blockers.push("Create a new engagement before rehiring this person.".into());
    }
    if let Some(message) = &facts.staff_blocker {
        blockers.push(message.clone());
    }
    if incoming && !placement_only && facts.accounts.is_empty() {
        blockers.push(
            "Identity verification and account linking are required before requesting access."
                .into(),
        );
    }
    let removed: Vec<String> = facts
        .old
        .iter()
        .filter(|g| !incoming || (!placement_only && g.source == "lifecycle"))
        .map(|g| g.role.clone())
        .collect();
    let definition: Option<Value> = if incoming && !placement_only {
        facts
            .revision_raw
            .as_deref()
            .map(|raw| serde_json::from_str::<Value>(raw).unwrap_or(Value::Null))
    } else {
        None
    };
    let added: Vec<String> = match &facts.revision_def {
        Some(def) if incoming && !placement_only => def.grant_role_ids.clone(),
        _ => vec![],
    };
    let affected_computers: Vec<String> = match &facts.revision_def {
        Some(def) if incoming && !placement_only => def
            .windows_policies
            .iter()
            .filter_map(|p| p.computer_target.clone())
            .collect(),
        _ => vec![],
    };
    let token = preview_token(input, engagement, &facts, placement_only);
    let recommendation = if incoming {
        Some(Recommendation {
            level_name: facts
                .recommended_leave
                .as_ref()
                .map(|r| r.level_name.clone()),
            currency: facts.recommended_pay.as_ref().map(|r| r.currency.clone()),
            monthly_amount_minor: facts
                .recommended_pay
                .as_ref()
                .map(|r| r.monthly_amount_minor),
            annual_days: facts
                .recommended_leave
                .as_ref()
                .and_then(|r| r.annual_days.clone()),
            sick_days: facts
                .recommended_leave
                .as_ref()
                .and_then(|r| r.sick_days.clone()),
        })
    } else {
        None
    };
    PreviewResult {
        recommendation,
        token,
        ready: blockers.is_empty(),
        blockers,
        legacy_case_to_supersede: facts.legacy.clone(),
        definition,
        removed,
        added,
        accounts: facts.accounts.clone(),
        affected_positions: vec![],
        affected_people: vec![engagement.legal_name.clone()],
        affected_computers,
    }
}

/// Retained save result under `{data}` (200): `{id,version,status}`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SaveResult {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupersedeRef {
    pub id: String,
    pub expected_version: i64,
}

/// Retained route-level strict parse of `supersedeLegacyCase`
/// (`{id,expectedVersion}` strict) plus the catch-all fence:
/// present on any branch other than placements submit is
/// `LEGACY_SUPERSEDE_INVALID` (422) before input parsing.
pub fn parse_supersede(
    body: &Value,
    placement_submit: bool,
) -> Result<Option<SupersedeRef>, BusinessError> {
    let present = body.as_object().and_then(|o| o.get("supersedeLegacyCase"));
    let Some(raw) = present else {
        return Ok(None);
    };
    if !placement_submit {
        return Err(err(
            FailureKind::InvalidInput,
            "LEGACY_SUPERSEDE_INVALID",
            "Confirm a legacy case only when submitting an HR placement.",
        ));
    }
    let object = raw
        .as_object()
        .ok_or_else(|| validation("Use the exact supersede fields with valid values."))?;
    if object.len() != 2 {
        return Err(validation(
            "Use the exact supersede fields with valid values.",
        ));
    }
    let id = object
        .get("id")
        .and_then(bounded_id)
        .ok_or_else(|| validation("Use the exact supersede fields with valid values."))?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(positive)
        .ok_or_else(|| validation("Use the exact supersede fields with valid values."))?;
    Ok(Some(SupersedeRef {
        id,
        expected_version,
    }))
}

/// Retained replay payload JSON (`{input,submit,token,
/// placementOnly,supersedeLegacyCase}`, undefined members omitted).
pub fn save_payload_json(
    input: &LifecycleInput,
    submit: bool,
    token: Option<&Value>,
    placement_only: bool,
    supersede: Option<&SupersedeRef>,
) -> String {
    let mut out = format!(
        "{{\"input\":{},\"submit\":{}",
        lifecycle_input_json(input),
        submit,
    );
    if let Some(token) = token {
        out.push_str(&format!(
            ",\"token\":{}",
            serde_json::to_string(token).unwrap_or_else(|_| "null".into())
        ));
    }
    out.push_str(&format!(",\"placementOnly\":{}", placement_only));
    if let Some(s) = supersede {
        out.push_str(&format!(
            ",\"supersedeLegacyCase\":{{\"id\":{},\"expectedVersion\":{}}}",
            quoted(&s.id),
            s.expected_version,
        ));
    }
    out.push('}');
    out
}

pub const CLEARANCE_KINDS: [&str; 6] = [
    "hr",
    "handover",
    "equipment",
    "directory",
    "payroll",
    "finance",
];
pub const CLEARANCE_LABELS: [(&str, &str); 6] = [
    ("hr", "Review HR records and documents"),
    ("handover", "Hand over work and pending approvals"),
    ("equipment", "Return equipment and assets"),
    ("directory", "End access and verify directory"),
    ("payroll", "Review final payroll"),
    (
        "finance",
        "Clear expenses, advances and outstanding balances",
    ),
];
pub const CLEARANCE_PERMISSIONS: [(&str, Option<&str>); 6] = [
    ("hr", Some("people.manage")),
    ("handover", None),
    ("equipment", None),
    ("directory", Some("iam.directory.manage")),
    ("payroll", Some("payroll.prepare")),
    ("finance", Some("finance.write")),
];

pub fn clearance_label(kind: &str) -> &'static str {
    CLEARANCE_LABELS
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, label)| *label)
        .unwrap_or("")
}

pub fn clearance_permission(kind: &str) -> Option<&'static str> {
    CLEARANCE_PERMISSIONS
        .iter()
        .find(|(k, _)| *k == kind)
        .and_then(|(_, permission)| *permission)
}

/// Planned notification statement returned by the composition
/// Collaboration port (native planner shape: SQL + typed values).
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedStatement {
    pub sql: String,
    pub values: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClearanceTask {
    pub task_id: String,
    pub kind: String,
    pub label: String,
    pub owner: Option<String>,
    pub privileged: bool,
    pub due_date: Option<String>,
    pub notify: Option<PlannedStatement>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GenericTask {
    pub task_id: String,
    pub title: String,
    pub privileged: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LegacyPlan {
    pub id: String,
    pub version: i64,
}

/// Fully evaluated save decision for the Pg unit (retained step
/// order is encoded by field presence, executed in postgres.rs).
#[derive(Clone, Debug, PartialEq)]
pub struct SavePlan {
    pub record_id: String,
    pub operation: &'static str,
    pub state: String,
    pub version: i64,
    pub result: SaveResult,
    pub placement_only: bool,
    pub person_id: String,
    pub engagement_id: String,
    pub kind: String,
    pub effective_at: i64,
    pub departure_reason: String,
    pub input_json: String,
    pub snapshot_json: String,
    pub legacy: Option<LegacyPlan>,
    pub case_current_guard: bool,
    pub binding: Option<Binding>,
    pub position_id: Option<String>,
    pub outgoing_cutoff: bool,
    pub clearance_tasks: Vec<ClearanceTask>,
    pub generic_tasks: Vec<GenericTask>,
    pub it_assignee_id: Option<String>,
}

/// Facts the application read for `evaluate_save`, in retained
/// read order. `eligible` aligns with `CLEARANCE_KINDS` and is
/// only consulted for retirement submits.
pub struct SaveFacts {
    pub engagement: EngagementRow,
    pub preview: PreviewResult,
    pub current: Option<CurrentCase>,
    pub active_case: bool,
    pub protected_owner: bool,
    pub binding: Option<Binding>,
    pub save_position: Option<SavePosition>,
    pub settings: Option<SettingsDef>,
    pub manager_user: Option<String>,
    pub eligible: [bool; 6],
}

/// Retained `saveLifecycle` checks in order, then plan shaping.
/// `token` is the raw client preview token (any JSON value).
#[allow(clippy::too_many_arguments)]
pub fn evaluate_save(
    actor: &LifecycleActor,
    input: &LifecycleInput,
    submit: bool,
    placement_only: bool,
    supersede: Option<&SupersedeRef>,
    token: Option<&Value>,
    record_id: &str,
    facts: SaveFacts,
) -> Result<SavePlan, BusinessError> {
    let engagement = &facts.engagement;
    let preview = &facts.preview;
    let current = &facts.current;
    if placement_only
        && current
            .as_ref()
            .is_some_and(|c| c.workflow.as_deref() == Some("legacy"))
    {
        return Err(changed(
            "Start a new HR placement and explicitly supersede the legacy access case.",
        ));
    }
    let incoming = input.incoming();
    if supersede.is_some() && (!placement_only || !submit || !incoming) {
        return Err(err(
            FailureKind::InvalidInput,
            "LEGACY_SUPERSEDE_INVALID",
            "Legacy access cases can be superseded only when submitting an HR placement.",
        ));
    }
    let legacy = if placement_only && submit && incoming {
        preview.legacy_case_to_supersede.clone()
    } else {
        None
    };
    if legacy.is_some() && supersede.is_none() {
        return Err(err(
            FailureKind::InvalidInput,
            "LEGACY_SUPERSEDE_REQUIRED",
            "Confirm that the existing access case will be cancelled before submitting this HR placement.",
        ));
    }
    if let Some(s) = supersede {
        let matches = legacy
            .as_ref()
            .is_some_and(|l| s.id == l.id && s.expected_version == l.version && record_id != l.id);
        if !matches {
            return Err(changed(
                "The existing access case changed. Preview the HR placement again.",
            ));
        }
    }
    if input.kind == "onboarding" && facts.active_case {
        return Err(err(
            FailureKind::Conflict,
            "TRANSFER_REQUIRED",
            "This engagement has already been onboarded. Use a transfer to review replacement access.",
        ));
    }
    if input.id.is_some() {
        let editable = current.as_ref().is_some_and(|c| {
            (c.status == "draft" || c.status == "waiting_it")
                && c.person_id == input.person_id
                && c.kind == input.kind
                && c.engagement_id == input.engagement_id
        });
        if !editable {
            return Err(changed(
                "Only this person's draft or waiting case can be edited.",
            ));
        }
    }
    if submit {
        let token_ok = matches!(token, Some(Value::String(t)) if t == &preview.token);
        if !token_ok {
            return Err(err(
                FailureKind::Conflict,
                "PREVIEW_CHANGED",
                "Review the current access and affected accounts before submitting.",
            ));
        }
    }
    if input.departure_reason == "retirement" && input.kind != "offboarding" {
        return Err(err(
            FailureKind::InvalidInput,
            "RETIREMENT_KIND",
            "Retirement uses offboarding.",
        ));
    }
    let outgoing = input.outgoing();
    if outgoing {
        require_company(actor)?;
        if engagement.status == "ended" {
            return Err(err(
                FailureKind::Conflict,
                "ENGAGEMENT_ENDED",
                "This engagement has already ended. Choose the current engagement.",
            ));
        }
        if let Some(last) = &input.last_working_date {
            if last.as_str() < engagement.start_date.as_str() {
                return Err(err(
                    FailureKind::InvalidInput,
                    "INVALID_DATES",
                    "The last working date cannot precede the engagement start date.",
                ));
            }
        }
        if preview.accounts.iter().any(|a| a == &actor.user_id) {
            return Err(err(
                FailureKind::Forbidden,
                "SELF_ACCESS_CHANGE",
                "Another HR administrator must end or suspend your access.",
            ));
        }
        if facts.protected_owner {
            return Err(err(
                FailureKind::Conflict,
                "PROTECTED_ADMINISTRATOR",
                "Use the protected administrator workflow before ending this person's access.",
            ));
        }
        if input.kind == "offboarding" && input.last_working_date.is_none() {
            return Err(err(
                FailureKind::InvalidInput,
                "LAST_WORKING_DATE_REQUIRED",
                "Specify the last working date.",
            ));
        }
    }
    if submit && placement_only && !preview.ready {
        let joined = preview.blockers.join(" ");
        return Err(err(
            FailureKind::InvalidInput,
            "PLACEMENT_NOT_READY",
            dyn_message(joined),
        ));
    }
    let state = if !submit {
        "draft"
    } else if outgoing || placement_only {
        "scheduled"
    } else if preview.ready {
        "pending_review"
    } else {
        "waiting_it"
    };
    let snapshot_json = format!(
        "{{\"engagementVersion\":{},\"engagementPlacement\":{{\"position_id\":{},\"branch_id\":{},\"department_id\":{},\"level_id\":{},\"manager_person_id\":{},\"job_title\":{},\"status\":{},\"start_date\":{},\"end_date\":{}}},\"levelId\":{},\"positionBranch\":{},\"positionDepartment\":{}}}",
        engagement.version,
        quoted_opt(&engagement.position_id),
        quoted_opt(&engagement.branch_id),
        quoted_opt(&engagement.department_id),
        quoted_opt(&engagement.level_id),
        quoted_opt(&engagement.manager_person_id),
        quoted(&engagement.job_title),
        quoted(&engagement.status),
        quoted(&engagement.start_date),
        quoted_opt(&engagement.end_date),
        quoted_opt(&facts.save_position.as_ref().map(|p| p.level_id.clone())),
        quoted_opt(
            &facts
                .save_position
                .as_ref()
                .and_then(|p| p.branch_id.clone())
        ),
        quoted_opt(
            &facts
                .save_position
                .as_ref()
                .and_then(|p| p.department_id.clone())
        ),
    );
    let retirement = submit && input.departure_reason == "retirement";
    let mut clearance_tasks: Vec<ClearanceTask> = Vec::new();
    let mut generic_tasks: Vec<GenericTask> = Vec::new();
    let settings_it = facts
        .settings
        .as_ref()
        .and_then(|s| s.it_assignee_id.clone());
    if retirement {
        let owners: [Option<String>; 6] = [
            Some(actor.user_id.clone()),
            facts.manager_user.clone(),
            input.clearance_owners.equipment.clone(),
            settings_it.clone(),
            input.clearance_owners.payroll.clone(),
            input.clearance_owners.finance.clone(),
        ];
        for (index, kind) in CLEARANCE_KINDS.iter().enumerate() {
            let mut owner = owners[index].clone();
            if let Some(owner_id) = &owner {
                if !facts.eligible[index] {
                    if matches!(*kind, "equipment" | "payroll" | "finance") {
                        return Err(err(
                            FailureKind::InvalidInput,
                            "CLEARANCE_ASSIGNEE",
                            "Choose a currently eligible clearance owner.",
                        ));
                    }
                    let _ = owner_id;
                    owner = None;
                }
            }
            clearance_tasks.push(ClearanceTask {
                task_id: format!("{record_id}-clearance-{kind}"),
                kind: (*kind).to_owned(),
                label: clearance_label(kind).to_owned(),
                owner,
                privileged: *kind == "directory",
                due_date: input.last_working_date.clone(),
                notify: None,
            });
        }
    } else if submit {
        let settings = facts.settings.as_ref();
        let stored = if outgoing {
            settings
                .and_then(|s| s.offboarding_tasks.clone())
                .unwrap_or_else(|| {
                    vec![
                        "Hand over work and pending approvals".to_owned(),
                        "Return assigned equipment".to_owned(),
                    ]
                })
        } else {
            settings
                .and_then(|s| s.onboarding_tasks.clone())
                .unwrap_or_default()
        };
        let mut titles: Vec<(String, bool)> = stored.into_iter().map(|t| (t, false)).collect();
        if !outgoing && placement_only {
            titles.push(("Prepare access for employee placement".into(), true));
        }
        if let Some(def_raw) = &preview.definition {
            if let Ok(def) = parse_package_def(&def_raw.to_string()) {
                for (task_kind, label) in &def.tasks {
                    titles.push((
                        label.clone(),
                        !matches!(task_kind.as_str(), "equipment" | "handover"),
                    ));
                }
                for group in &def.directory_group_ids {
                    titles.push((format!("Prepare directory membership · {group}"), true));
                }
                for policy in &def.windows_policies {
                    let mut title = format!(
                        "Apply and verify GPO · {} · {}",
                        policy.name, policy.target_ou
                    );
                    if let Some(computer) = &policy.computer_target {
                        title.push_str(&format!(" · Computers: {computer}"));
                    }
                    titles.push((title, true));
                }
            }
        }
        if outgoing {
            titles.push((
                "Review linked directory accounts; ERPX cutoff is independent of directory completion"
                    .into(),
                true,
            ));
        }
        for (i, (title, privileged)) in titles.into_iter().enumerate() {
            generic_tasks.push(GenericTask {
                task_id: format!("{record_id}-task-{i}"),
                title,
                privileged,
            });
        }
    }
    let version = input.expected_version + 1;
    Ok(SavePlan {
        record_id: record_id.to_owned(),
        operation: if submit { OP_SUBMIT } else { OP_DRAFT },
        state: state.to_owned(),
        version,
        result: SaveResult {
            id: record_id.to_owned(),
            version,
            status: state.to_owned(),
        },
        placement_only,
        person_id: input.person_id.clone(),
        engagement_id: input.engagement_id.clone(),
        kind: input.kind.clone(),
        effective_at: input.effective_at,
        departure_reason: input.departure_reason.clone(),
        input_json: lifecycle_input_json(input),
        snapshot_json,
        legacy: legacy.map(|l| LegacyPlan {
            id: l.id,
            version: l.version,
        }),
        case_current_guard: current.is_some(),
        binding: facts.binding.clone(),
        position_id: input.position_id.clone(),
        outgoing_cutoff: submit && outgoing,
        clearance_tasks,
        generic_tasks,
        it_assignee_id: settings_it,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatchItem {
    pub engagement_id: String,
    pub position_id: String,
    pub manager_person_id: Option<String>,
    pub accept_recommended_leave: bool,
    pub supersede: Option<SupersedeRef>,
}

/// Parsed `placementBatchInput` (strict zod; retained route
/// parses it at the catch-all).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatchInput {
    pub effective_at: i64,
    pub timezone: String,
    pub reason: String,
    pub items: Vec<BatchItem>,
}

fn batch_validation(message: &'static str) -> BusinessError {
    validation(message)
}

fn strict_keys(
    object: &serde_json::Map<String, Value>,
    allowed: &[&str],
    message: &'static str,
) -> Result<(), BusinessError> {
    if object.keys().all(|k| allowed.contains(&k.as_str())) {
        Ok(())
    } else {
        Err(batch_validation(message))
    }
}

/// `placementBatchInput` parse (strict, retained parity).
pub fn parse_batch_input(body: &Value) -> Result<BatchInput, BusinessError> {
    let msg = "Use the exact placement batch fields with valid values.";
    let object = body.as_object().ok_or_else(|| batch_validation(msg))?;
    strict_keys(object, &["effectiveAt", "timezone", "reason", "items"], msg)?;
    let effective_at = object
        .get("effectiveAt")
        .and_then(positive)
        .ok_or_else(|| batch_validation(msg))?;
    let timezone = object
        .get("timezone")
        .and_then(Value::as_str)
        .filter(|v| valid_timezone(v))
        .ok_or_else(|| batch_validation(msg))?
        .to_owned();
    let reason = {
        let raw = object
            .get("reason")
            .and_then(Value::as_str)
            .ok_or_else(|| batch_validation(msg))?;
        let trimmed = raw.trim();
        if !(3..=1000).contains(&trimmed.chars().count()) {
            return Err(batch_validation(msg));
        }
        trimmed.to_owned()
    };
    let raw_items = object
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| batch_validation(msg))?;
    if raw_items.is_empty() || raw_items.len() > 20 {
        return Err(batch_validation(msg));
    }
    let mut items = Vec::with_capacity(raw_items.len());
    let mut seen: Vec<String> = Vec::new();
    for raw in raw_items {
        let item = raw.as_object().ok_or_else(|| batch_validation(msg))?;
        strict_keys(
            item,
            &[
                "engagementId",
                "positionId",
                "managerPersonId",
                "acceptRecommendedLeave",
                "supersedeLegacyCase",
            ],
            msg,
        )?;
        let engagement_id = item
            .get("engagementId")
            .and_then(bounded_id)
            .ok_or_else(|| batch_validation(msg))?;
        if seen.contains(&engagement_id) {
            return Err(batch_validation("Choose each employee once."));
        }
        seen.push(engagement_id.clone());
        let position_id = item
            .get("positionId")
            .and_then(bounded_id)
            .ok_or_else(|| batch_validation(msg))?;
        let manager_person_id = match item.get("managerPersonId") {
            Some(Value::Null) => None,
            Some(value) => Some(bounded_id(value).ok_or_else(|| batch_validation(msg))?),
            None => return Err(batch_validation(msg)),
        };
        let accept_recommended_leave = item
            .get("acceptRecommendedLeave")
            .and_then(Value::as_bool)
            .ok_or_else(|| batch_validation(msg))?;
        let supersede = match item.get("supersedeLegacyCase") {
            None => None,
            Some(raw_supersede) => {
                let s = raw_supersede
                    .as_object()
                    .ok_or_else(|| batch_validation(msg))?;
                strict_keys(s, &["id", "expectedVersion"], msg)?;
                Some(SupersedeRef {
                    id: s
                        .get("id")
                        .and_then(bounded_id)
                        .ok_or_else(|| batch_validation(msg))?,
                    expected_version: s
                        .get("expectedVersion")
                        .and_then(positive)
                        .ok_or_else(|| batch_validation(msg))?,
                })
            }
        };
        items.push(BatchItem {
            engagement_id,
            position_id,
            manager_person_id,
            accept_recommended_leave,
            supersede,
        });
    }
    Ok(BatchInput {
        effective_at,
        timezone,
        reason,
        items,
    })
}

/// Canonical parsed batch JSON in schema order (retained
/// `JSON.stringify(input)` for the batch token and replay hash).
pub fn batch_input_json(input: &BatchInput) -> String {
    let mut items = String::from("[");
    for (i, item) in input.items.iter().enumerate() {
        if i > 0 {
            items.push(',');
        }
        items.push_str(&format!(
            "{{\"engagementId\":{},\"positionId\":{},\"managerPersonId\":{},\"acceptRecommendedLeave\":{}",
            quoted(&item.engagement_id),
            quoted(&item.position_id),
            quoted_opt(&item.manager_person_id),
            item.accept_recommended_leave,
        ));
        if let Some(s) = &item.supersede {
            items.push_str(&format!(
                ",\"supersedeLegacyCase\":{{\"id\":{},\"expectedVersion\":{}}}",
                quoted(&s.id),
                s.expected_version,
            ));
        }
        items.push('}');
    }
    items.push(']');
    format!(
        "{{\"effectiveAt\":{},\"timezone\":{},\"reason\":{},\"items\":{}}}",
        input.effective_at,
        quoted(&input.timezone),
        quoted(&input.reason),
        items,
    )
}

/// Retained batch token (`ports.hash` of the JSON payload).
pub fn batch_token(input: &BatchInput, tokens: &[Option<String>]) -> String {
    let joined: Vec<String> = tokens
        .iter()
        .map(|t| match t {
            Some(t) => quoted(t),
            None => "null".to_owned(),
        })
        .collect();
    sha256_hex(&format!(
        "{{\"input\":{},\"tokens\":[{}]}}",
        batch_input_json(input),
        joined.join(",")
    ))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CurrentEmployee {
    pub engagement_id: String,
    pub person_id: String,
    pub status: String,
    pub position_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PreparedItem {
    Ready {
        engagement_id: String,
        input: LifecycleInput,
    },
    Error {
        engagement_id: String,
        error: String,
    },
}

/// Retained batch `prepare` mapping (pure part).
pub fn prepare_batch_items(
    batch: &BatchInput,
    people: &[CurrentEmployee],
    position_ids: &[String],
) -> Vec<PreparedItem> {
    batch
        .items
        .iter()
        .map(|item| {
            let person = people
                .iter()
                .find(|p| p.engagement_id == item.engagement_id);
            let position_ok = position_ids.iter().any(|id| id == &item.position_id);
            let error: Option<&str> = match person {
                None => Some("This employee is no longer current in this Company."),
                Some(person) if person.status == "ended" => {
                    Some("This employee is no longer current in this Company.")
                }
                Some(_) if !position_ok => Some("Choose an active position in this Company."),
                Some(person)
                    if person.position_id.as_deref() == Some(item.position_id.as_str()) =>
                {
                    Some("This employee already holds this position.")
                }
                _ => None,
            };
            match (error, person) {
                (Some(error), _) => PreparedItem::Error {
                    engagement_id: item.engagement_id.clone(),
                    error: error.to_owned(),
                },
                (None, None) => PreparedItem::Error {
                    engagement_id: item.engagement_id.clone(),
                    error: "This employee is no longer current in this Company.".to_owned(),
                },
                (None, Some(person)) => PreparedItem::Ready {
                    engagement_id: item.engagement_id.clone(),
                    input: LifecycleInput {
                        id: None,
                        expected_version: 0,
                        kind: if person.status == "onboarding" {
                            "onboarding".into()
                        } else {
                            "transfer".into()
                        },
                        person_id: person.person_id.clone(),
                        engagement_id: item.engagement_id.clone(),
                        position_id: Some(item.position_id.clone()),
                        manager_person_id: item.manager_person_id.clone(),
                        accept_recommended_pay: false,
                        accept_recommended_leave: item.accept_recommended_leave,
                        effective_at: batch.effective_at,
                        departure_reason: "other".into(),
                        timezone: batch.timezone.clone(),
                        clearance_owners: ClearanceOwners {
                            equipment: None,
                            payroll: None,
                            finance: None,
                        },
                        last_working_date: None,
                        reason: batch.reason.clone(),
                    },
                },
            }
        })
        .collect()
}

/// Retained per-item batch preview row.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct BatchItemPreview {
    #[serde(rename = "engagementId")]
    pub engagement_id: String,
    pub ready: bool,
    pub blockers: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(
        rename = "legacyCaseToSupersede",
        skip_serializing_if = "Option::is_none"
    )]
    pub legacy_case_to_supersede: Option<Option<LegacySupersede>>,
    #[serde(rename = "affectedPeople", skip_serializing_if = "Option::is_none")]
    pub affected_people: Option<usize>,
}

/// Retained batch preview response (200 `{data}`).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct BatchPreview {
    pub ready: bool,
    pub items: Vec<BatchItemPreview>,
    pub token: Option<String>,
}

/// Retained batch submit result `{ids,count}`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BatchResult {
    pub ids: Vec<String>,
    pub count: i64,
}

/// Retained Calendar task completion result (native Calendar
/// `task.complete` receipt shape).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TaskResult {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub warnings: Vec<String>,
}

/// `{expectedVersion}` posInt body field (task complete route).
pub fn parse_task_body(body: &Value) -> Result<i64, BusinessError> {
    body.as_object()
        .and_then(|o| o.get("expectedVersion"))
        .and_then(positive)
        .ok_or_else(|| validation("Choose the current task version."))
}

pub fn batch_key_gate(key: &str) -> Result<(), BusinessError> {
    if !valid_commit_key(key) {
        return Err(err(
            FailureKind::InvalidInput,
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_people_lifecycle_writes::LifecycleActor;

    fn actor() -> LifecycleActor {
        LifecycleActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            assignment_id: "asg-1".into(),
            permissions: vec!["people.manage".into()],
            ..Default::default()
        }
    }

    fn input_json() -> Value {
        serde_json::json!({
            "expectedVersion": 0, "kind": "onboarding", "personId": "p-1",
            "engagementId": "e-1", "positionId": "pos-1", "effectiveAt": 5000,
            "reason": "Joining the team"
        })
    }

    #[test]
    fn lifecycle_input_defaults_and_canonical_json() {
        let parsed = parse_lifecycle_input(&input_json()).unwrap();
        assert_eq!(parsed.timezone, "Asia/Bangkok");
        assert_eq!(parsed.departure_reason, "other");
        assert!(!parsed.accept_recommended_pay);
        assert_eq!(parsed.manager_person_id, None);
        let json = lifecycle_input_json(&parsed);
        assert!(json.starts_with("{\"expectedVersion\":0,\"kind\":\"onboarding\""));
        assert!(json.contains("\"managerPersonId\":null"));
        assert!(json.contains(
            "\"clearanceOwners\":{\"equipment\":null,\"payroll\":null,\"finance\":null}"
        ));
        assert!(json.contains("\"lastWorkingDate\":null"));
        // Unknown keys are stripped.
        let mut body = input_json();
        body.as_object_mut()
            .unwrap()
            .insert("extra".into(), serde_json::json!(1));
        assert_eq!(parse_lifecycle_input(&body).unwrap(), parsed);
        // Reason is trimmed before the length gate.
        let mut body = input_json();
        body["reason"] = serde_json::json!("  ab  ");
        assert!(parse_lifecycle_input(&body).is_err());
    }

    #[test]
    fn supersede_fence_matches_retained_route() {
        let body = serde_json::json!({"supersedeLegacyCase": {"id": "c-1", "expectedVersion": 2}});
        let err = parse_supersede(&body, false).unwrap_err();
        assert_eq!(err.code, "LEGACY_SUPERSEDE_INVALID");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        let parsed = parse_supersede(&body, true).unwrap().unwrap();
        assert_eq!(parsed.id, "c-1");
        assert_eq!(parsed.expected_version, 2);
        let extra =
            serde_json::json!({"supersedeLegacyCase": {"id": "c-1", "expectedVersion": 2, "x": 1}});
        assert!(parse_supersede(&extra, true).is_err());
    }

    #[test]
    fn batch_prepare_and_token_are_stable() {
        let body = serde_json::json!({
            "effectiveAt": 7000, "timezone": "Asia/Bangkok", "reason": "Rotate placements",
            "items": [{"engagementId": "e-1", "positionId": "pos-2", "managerPersonId": null, "acceptRecommendedLeave": false}]
        });
        let batch = parse_batch_input(&body).unwrap();
        let people = vec![CurrentEmployee {
            engagement_id: "e-1".into(),
            person_id: "p-1".into(),
            status: "active".into(),
            position_id: Some("pos-1".into()),
        }];
        let prepared = prepare_batch_items(&batch, &people, &["pos-2".into()]);
        match &prepared[0] {
            PreparedItem::Ready { input, .. } => {
                assert_eq!(input.kind, "transfer");
                assert_eq!(input.person_id, "p-1");
                assert_eq!(input.expected_version, 0);
            }
            other => panic!("expected ready, got {other:?}"),
        }
        let token = batch_token(&batch, &[Some("tok-1".into())]);
        assert_eq!(token.len(), 64);
        assert_eq!(token, batch_token(&batch, &[Some("tok-1".into())]));
        assert!(require_batch_authority(&actor()).is_err()); // lacks organization.manage
    }

    #[test]
    fn package_def_consumes_stored_fields() {
        let raw = r#"{"account":"local","connectionId":null,"grants":[{"roleId":"r-1"}],"groupIds":[],"directoryGroupIds":["g-1"],"windowsPolicies":[{"id":"w-1","name":"Pol","processor":"admx","targetOu":"OU=X","securityGroup":null,"computerTarget":"PC-1","scope":"computer"}],"tasks":[{"kind":"equipment","label":"Laptop"}]}"#;
        let def = parse_package_def(raw).unwrap();
        assert_eq!(def.account.as_deref(), Some("local"));
        assert_eq!(def.grant_role_ids, vec!["r-1"]);
        assert_eq!(
            def.windows_policies[0].computer_target.as_deref(),
            Some("PC-1")
        );
        assert!(parse_package_def("{").is_err());
    }
}
