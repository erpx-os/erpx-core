//! Pure DTOs, schema gates and decision order for the people
//! templates + lifecycle extras family: `saveHoldingTemplate`,
//! `adoptHoldingTemplate` (application `application/people-templates.ts`,
//! schemas `domain/people-templates.ts` + UI `people-templates` /
//! `people-lifecycle`), `previewPackage` / `savePackage`,
//! `bindPositionPackage`, `requestLifecycleAccess` (application
//! `application/people-lifecycle.ts`) and `prepareFinalPay`
//! (application `application/people-payroll.ts`, schema
//! `domain/people-payroll.ts`). No I/O here.

use crate::adapters::native_r3_people_lifecycle_writes::valid_iso_date;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const OP_TEMPLATE_PUBLISH: &str = "people.template.publish";
pub const OP_TEMPLATE_ADOPT: &str = "people.template.adopt";
pub const OP_PACKAGE_DRAFT: &str = "people.package.draft";
pub const OP_PACKAGE_PUBLISH: &str = "people.package.publish";
pub const OP_POSITION_PREVIEW: &str = "people.position.preview";
pub const OP_POSITION_BIND: &str = "people.position.bind";
pub const OP_REQUEST_ACCESS: &str = "people.lifecycle.request-access";
pub const OP_FINAL_PAY: &str = "people.payroll.final-pay.prepare";
pub const MAX_BODY: usize = 64 * 1024;

/// Gateway-trusted actor for the extras gates (thin context headers
/// plus the Holding context header the templates `scope()` gate
/// consumes, as in the catch-all reads slice).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExtrasActor {
    pub company_id: String,
    pub holding_id: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl ExtrasActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_LIFECYCLE_EXTRAS_UNAVAILABLE",
        "The native People Payroll lifecycle extras service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_LIFECYCLE_EXTRAS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn err(status: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(status, code, message)
}

/// Retained dynamic-message errors (`BusinessError` messages are
/// static; the landed cases slice leaks the joined text the same
/// way for blocker messages).
pub fn dyn_message(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

pub fn permission_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

/// Retained templates `scope()` holding gate (403).
pub fn holding_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "HOLDING_REQUIRED",
        "Choose a Company within a Holding.",
    )
}

/// Retained `company(actor)` gate (packages/position).
pub fn company_scope_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "COMPANY_SCOPE_REQUIRED",
        "Choose the Company workspace to prepare shared access.",
    )
}

/// Retained `fail()` default (409 `PEOPLE_CHANGED`).
pub fn people_changed(message: &'static str) -> BusinessError {
    err(FailureKind::Conflict, "PEOPLE_CHANGED", message)
}

pub fn require_permission(actor: &ExtrasActor, permission: &str) -> Result<(), BusinessError> {
    if actor.has(permission) {
        Ok(())
    } else {
        Err(permission_required())
    }
}

/// Retained templates scope: holding present (`companyScope` runs
/// against the gateway-trusted Company header actor). Returns the
/// holding id the template rows bind against.
pub fn require_holding(actor: &ExtrasActor) -> Result<&str, BusinessError> {
    actor.holding_id.as_deref().ok_or_else(holding_required)
}

/// Retained order for packages/position: `authorize` then `company`.
pub fn require_package_gate(actor: &ExtrasActor) -> Result<(), BusinessError> {
    require_permission(actor, "iam.directory.manage")?;
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(company_scope_required());
    }
    Ok(())
}

/// Retained `visible(actor, row)` scope filter.
pub fn visible(actor: &ExtrasActor, branch_id: Option<&str>, department_id: Option<&str>) -> bool {
    actor
        .branch_id
        .as_ref()
        .is_none_or(|branch| branch_id == Some(branch.as_str()))
        && actor
            .department_id
            .as_ref()
            .is_none_or(|department| department_id == Some(department.as_str()))
}

pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn validation(message: &'static str) -> BusinessError {
    invalid("VALIDATION_FAILED", message)
}

fn chars(value: &str) -> usize {
    value.chars().count()
}

fn int_value(value: &Value) -> Option<i64> {
    if value.is_i64() || value.is_u64() {
        value.as_i64()
    } else {
        None
    }
}

fn positive(value: &Value) -> Option<i64> {
    int_value(value).filter(|number| *number > 0)
}

fn nonnegative(value: &Value) -> Option<i64> {
    int_value(value).filter(|number| *number >= 0)
}

pub fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn quoted_list(values: &[String]) -> String {
    let parts: Vec<String> = values.iter().map(|value| quoted(value)).collect();
    format!("[{}]", parts.join(","))
}

/// Retained workflow fingerprint with the thin header actor (same
/// class as the landed lifecycle writes slice; a receipt written by
/// the retained TS commit carries the full WorkContext summary and
/// will not replay here).
pub fn request_hash(
    actor: &ExtrasActor,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> String {
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":\"\",\"authority\":null,\"company\":{},\"branch\":null,\"department\":null,\"operation\":{},\"recordId\":{},\"input\":{}}}",
        quoted(&actor.user_id),
        quoted(&actor.assignment_id),
        quoted(&actor.company_id),
        quoted(operation),
        quoted(record_id),
        input_json,
    ))
}

/// `{expectedVersion}` positive body field (handler zod parity).
pub fn parse_expected_version(body: &Value) -> Result<i64, BusinessError> {
    body.as_object()
        .and_then(|object| object.get("expectedVersion"))
        .and_then(positive)
        .ok_or_else(|| validation("Choose the current lifecycle version."))
}

// --- Holding template definition (UI holdingTemplateDefinition) ---

/// One template attribute field (retained `attributeInput` minus
/// id/expectedVersion/reason, plus the stable `key`).
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateField {
    pub label: String,
    pub help: String,
    pub target: String,
    pub field_type: String,
    pub required: bool,
    pub options: Vec<String>,
    pub archived: bool,
    pub owner_role: Option<String>,
    pub read_roles: Option<Vec<String>>,
    pub write_roles: Option<Vec<String>>,
    pub branch_override: Option<bool>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TemplateDefinition {
    pub onboarding_tasks: Vec<String>,
    pub offboarding_tasks: Vec<String>,
    pub attributes: Vec<TemplateField>,
}

fn trimmed_tasks(value: &Value, max_items: usize) -> Option<Vec<String>> {
    let items = value.as_array()?;
    if items.len() > max_items {
        return None;
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let text = item.as_str()?.trim();
        if !(2..=300).contains(&chars(text)) {
            return None;
        }
        out.push(text.to_owned());
    }
    Some(out)
}

fn valid_key(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(byte) if byte.is_ascii_lowercase())
        && value.len() >= 2
        && value.len() <= 61
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Retained `id` schema (`z.string().min(1).max(180)`).
fn id180(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    if (1..=180).contains(&chars(text)) {
        Some(text.to_owned())
    } else {
        None
    }
}

fn parse_template_field(value: &Value) -> Option<TemplateField> {
    let object = value.as_object()?;
    let label_raw = object.get("label")?.as_str()?.trim();
    if !(2..=100).contains(&chars(label_raw)) {
        return None;
    }
    let help = match object.get("help") {
        None | Some(Value::Null) => String::new(),
        Some(value) => {
            let text = value.as_str()?;
            if chars(text) > 500 {
                return None;
            }
            text.to_owned()
        }
    };
    let target = object.get("target")?.as_str()?;
    if !matches!(target, "person" | "group" | "unit") {
        return None;
    }
    let field_type = object.get("type")?.as_str()?;
    if !matches!(
        field_type,
        "text" | "number" | "date" | "checkbox" | "single-select" | "multi-select"
    ) {
        return None;
    }
    let required = match object.get("required") {
        None => false,
        Some(value) => value.as_bool()?,
    };
    let options = match object.get("options") {
        None => Vec::new(),
        Some(value) => {
            let items = value.as_array()?;
            if items.len() > 100 {
                return None;
            }
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let text = item.as_str()?.trim();
                if !(1..=100).contains(&chars(text)) {
                    return None;
                }
                out.push(text.to_owned());
            }
            out
        }
    };
    let archived = match object.get("archived") {
        None => false,
        Some(value) => value.as_bool()?,
    };
    let owner_role = match object.get("ownerRole") {
        None | Some(Value::Null) => None,
        Some(value) => Some(id180(value)?),
    };
    let roles = |key: &str| -> Option<Option<Vec<String>>> {
        match object.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(value) => {
                let items = value.as_array()?;
                if items.len() > 100 {
                    return None;
                }
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(id180(item)?);
                }
                Some(Some(out))
            }
        }
    };
    let read_roles = roles("readRoles")?;
    let write_roles = roles("writeRoles")?;
    let branch_override = match object.get("branchOverride") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_bool()?),
    };
    let key = object.get("key")?.as_str()?;
    if !valid_key(key) {
        return None;
    }
    // Untouched superRefine on the retained attribute input.
    if field_type.ends_with("select") {
        let mut seen = std::collections::BTreeSet::new();
        if options.is_empty() || options.iter().any(|option| !seen.insert(option.clone())) {
            return None;
        }
    }
    if let (Some(read), Some(write)) = (&read_roles, &write_roles) {
        if !read.is_empty() && write.iter().any(|role| !read.contains(role)) {
            return None;
        }
    }
    Some(TemplateField {
        label: label_raw.to_owned(),
        help,
        target: target.to_owned(),
        field_type: field_type.to_owned(),
        required,
        options,
        archived,
        owner_role,
        read_roles,
        write_roles,
        branch_override,
        key: key.to_owned(),
    })
}

/// `holdingTemplateDefinition` parse (non-strict, retained parity).
pub fn parse_template_definition(value: &Value) -> Option<TemplateDefinition> {
    let object = value.as_object()?;
    let onboarding_tasks = trimmed_tasks(object.get("onboardingTasks")?, 50)?;
    let offboarding_tasks = trimmed_tasks(object.get("offboardingTasks")?, 50)?;
    let items = object.get("attributes")?.as_array()?;
    if items.len() > 50 {
        return None;
    }
    let mut attributes = Vec::with_capacity(items.len());
    for item in items {
        attributes.push(parse_template_field(item)?);
    }
    let mut keys = std::collections::BTreeSet::new();
    if attributes
        .iter()
        .any(|field| !keys.insert(field.key.clone()))
    {
        return None;
    }
    Some(TemplateDefinition {
        onboarding_tasks,
        offboarding_tasks,
        attributes,
    })
}

/// Stored field config (key stripped) in retained schema order.
pub fn field_config_json(field: &TemplateField) -> String {
    let mut out = format!(
        "{{\"label\":{},\"help\":{},\"target\":{},\"type\":{},\"required\":{},\"options\":{},\"archived\":{}",
        quoted(&field.label),
        quoted(&field.help),
        quoted(&field.target),
        quoted(&field.field_type),
        field.required,
        quoted_list(&field.options),
        field.archived,
    );
    if let Some(owner) = &field.owner_role {
        out.push_str(&format!(",\"ownerRole\":{}", quoted(owner)));
    }
    if let Some(read) = &field.read_roles {
        out.push_str(&format!(",\"readRoles\":{}", quoted_list(read)));
    }
    if let Some(write) = &field.write_roles {
        out.push_str(&format!(",\"writeRoles\":{}", quoted_list(write)));
    }
    if let Some(branch) = field.branch_override {
        out.push_str(&format!(",\"branchOverride\":{branch}"));
    }
    out.push('}');
    out
}

fn field_json(field: &TemplateField) -> String {
    let config = field_config_json(field);
    format!(
        "{},\"key\":{}}}",
        &config[..config.len() - 1],
        quoted(&field.key)
    )
}

/// Stored definition JSON in retained schema order.
pub fn template_definition_json(definition: &TemplateDefinition) -> String {
    let fields: Vec<String> = definition.attributes.iter().map(field_json).collect();
    format!(
        "{{\"onboardingTasks\":{},\"offboardingTasks\":{},\"attributes\":[{}]}}",
        quoted_list(&definition.onboarding_tasks),
        quoted_list(&definition.offboarding_tasks),
        fields.join(","),
    )
}

// --- Templates: publish / adopt inputs and rows ---

#[derive(Clone, Debug, PartialEq)]
pub struct PublishInput {
    pub id: Option<String>,
    pub expected_version: i64,
    pub name: String,
    pub definition: TemplateDefinition,
    pub reason: String,
}

fn publish_validation() -> BusinessError {
    validation("Use the exact Holding template fields with valid values.")
}

/// `holdingTemplateInput` parse (non-strict, retained parity).
pub fn parse_publish(body: &Value) -> Result<PublishInput, BusinessError> {
    let object = body.as_object().ok_or_else(publish_validation)?;
    let id = match object.get("id") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_str().ok_or_else(publish_validation)?.to_owned()),
    };
    let expected_version = object
        .get("expectedVersion")
        .and_then(nonnegative)
        .ok_or_else(publish_validation)?;
    let name_raw = object
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(publish_validation)?
        .trim();
    if !(2..=120).contains(&chars(name_raw)) {
        return Err(publish_validation());
    }
    let definition =
        parse_template_definition(object.get("definition").ok_or_else(publish_validation)?)
            .ok_or_else(publish_validation)?;
    let reason_raw = object
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(publish_validation)?
        .trim();
    if !(3..=1000).contains(&chars(reason_raw)) {
        return Err(publish_validation());
    }
    Ok(PublishInput {
        id,
        expected_version,
        name: name_raw.to_owned(),
        definition,
        reason: reason_raw.to_owned(),
    })
}

/// Parsed publish input in schema order (retained fingerprint and
/// command payload both consume this).
pub fn publish_input_json(input: &PublishInput) -> String {
    let id = input
        .id
        .as_ref()
        .map_or_else(String::new, |id| format!("\"id\":{},", quoted(id)));
    format!(
        "{{\"{}expectedVersion\":{},\"name\":{},\"definition\":{},\"reason\":{}}}",
        id,
        input.expected_version,
        quoted(&input.name),
        template_definition_json(&input.definition),
        quoted(&input.reason),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct AdoptInput {
    pub template_id: String,
    pub revision: i64,
    pub reason: String,
    pub preview_token: Option<String>,
}

fn adopt_validation() -> BusinessError {
    validation("Use the exact template adoption fields with valid values.")
}

/// `adoptTemplateInput` parse (handler-side, retained parity).
pub fn parse_adopt(body: &Value) -> Result<AdoptInput, BusinessError> {
    let object = body.as_object().ok_or_else(adopt_validation)?;
    let template_id = object
        .get("templateId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(adopt_validation)?
        .to_owned();
    let revision = object
        .get("revision")
        .and_then(positive)
        .ok_or_else(adopt_validation)?;
    let reason_raw = object
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(adopt_validation)?
        .trim();
    if !(3..=1000).contains(&chars(reason_raw)) {
        return Err(adopt_validation());
    }
    let preview_token = match object.get("previewToken") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_str().ok_or_else(adopt_validation)?.to_owned()),
    };
    Ok(AdoptInput {
        template_id,
        revision,
        reason: reason_raw.to_owned(),
        preview_token,
    })
}

pub fn adopt_input_json(input: &AdoptInput) -> String {
    let token = input
        .preview_token
        .as_ref()
        .map_or_else(String::new, |token| {
            format!(",\"previewToken\":{}", quoted(token))
        });
    format!(
        "{{\"templateId\":{},\"revision\":{},\"reason\":{}{}}}",
        quoted(&input.template_id),
        input.revision,
        quoted(&input.reason),
        token,
    )
}

/// `people_holding_templates` row (retained `SELECT *` projected in
/// DDL column order; definition rides as PG JSONB text).
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateRow {
    pub id: String,
    pub holding_id: String,
    pub version: i64,
    pub name: String,
    pub definition_text: String,
    pub created_by: String,
    pub updated_at: i64,
}

/// `people_lifecycle_settings` row (`SELECT *` projection).
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsRow {
    pub company_id: String,
    pub version: i64,
    pub definition_text: String,
}

/// Retained adopt preview stamp: sha256 of
/// `{template, settings?, attributes}` with the template/settings
/// definition texts embedded verbatim (PG JSONB text order, as the
/// retained driver-JSON round trip emits).
pub fn template_stamp(
    template: &TemplateRow,
    settings: Option<&SettingsRow>,
    attributes: &[AttrRow],
) -> String {
    let settings_part = settings.map_or_else(String::new, |row| {
        format!(
            ",\"settings\":{{\"company_id\":{},\"version\":{},\"definition\":{}}}",
            quoted(&row.company_id),
            row.version,
            row.definition_text,
        )
    });
    let attrs: Vec<String> = attributes
        .iter()
        .map(|row| {
            format!(
                "{{\"id\":{},\"version\":{},\"definition\":{}}}",
                quoted(&row.id),
                row.version,
                row.definition_text,
            )
        })
        .collect();
    sha256_hex(&format!(
        "{{\"template\":{{\"id\":{},\"holding_id\":{},\"version\":{},\"name\":{},\"definition\":{},\"created_by\":{},\"updated_at\":{}}}{},\"attributes\":[{}]}}",
        quoted(&template.id),
        quoted(&template.holding_id),
        template.version,
        quoted(&template.name),
        template.definition_text,
        quoted(&template.created_by),
        template.updated_at,
        settings_part,
        attrs.join(","),
    ))
}

/// Identity-owned attribute row (`peopleTemplateAttributes` port).
#[derive(Clone, Debug, PartialEq)]
pub struct AttrRow {
    pub id: String,
    pub version: i64,
    pub definition_text: String,
}

/// Retained result under `{data}` (200) for publish: `{id, version}`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PublishResult {
    pub id: String,
    pub version: i64,
}

/// Retained adopt result (preview and adopt share the shape).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AdoptResult {
    #[serde(rename = "previewToken")]
    pub preview_token: String,
    #[serde(rename = "onboardingTasks")]
    pub onboarding_tasks: Vec<String>,
    #[serde(rename = "offboardingTasks")]
    pub offboarding_tasks: Vec<String>,
    pub attributes: Vec<String>,
    pub message: String,
}

pub const ADOPT_MESSAGE: &str =
    "Existing values and personal grants are retained. New templates affect future HR/IT work.";

// --- Access package definition / input (UI packageDefinition) ---

#[derive(Clone, Debug, PartialEq)]
pub struct PolicyGrant {
    pub role_id: String,
    pub expected_role_revision: i64,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub valid_until: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowsPolicy {
    pub id: String,
    pub name: String,
    pub processor: String,
    pub target_ou: String,
    pub security_group: Option<String>,
    pub computer_target: Option<String>,
    pub scope: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackageTask {
    pub kind: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackageDefinition {
    pub name: String,
    pub account: String,
    pub connection_id: Option<String>,
    pub grants: Vec<PolicyGrant>,
    pub group_ids: Vec<String>,
    pub directory_group_ids: Vec<String>,
    pub windows_policies: Vec<WindowsPolicy>,
    pub tasks: Vec<PackageTask>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackageInput {
    pub id: Option<String>,
    pub expected_version: i64,
    pub definition: PackageDefinition,
    pub reason: String,
}

fn package_validation() -> BusinessError {
    validation("Use the exact access package fields with valid values.")
}

fn id_list(value: &Value, max_items: usize) -> Option<Vec<String>> {
    let items = value.as_array()?;
    if items.len() > max_items {
        return None;
    }
    items.iter().map(id180).collect()
}

fn nullable_id(value: Option<&Value>) -> Option<Option<String>> {
    match value {
        None => Some(None),
        Some(Value::Null) => Some(None),
        Some(value) => id180(value).map(Some),
    }
}

fn parse_policy_grant(value: &Value) -> Option<PolicyGrant> {
    let object = value.as_object()?;
    Some(PolicyGrant {
        role_id: id180(object.get("roleId")?)?,
        expected_role_revision: positive(object.get("expectedRoleRevision")?)?,
        scope_kind: match object.get("scopeKind")?.as_str()? {
            kind @ ("holding" | "branch" | "department") => kind.to_owned(),
            _ => return None,
        },
        scope_node_id: nullable_id(Some(object.get("scopeNodeId")?))?,
        valid_until: positive(object.get("validUntil")?)?,
    })
}

fn parse_windows_policy(value: &Value) -> Option<WindowsPolicy> {
    let object = value.as_object()?;
    let name = object.get("name")?.as_str()?;
    if !(1..=160).contains(&chars(name)) {
        return None;
    }
    let processor = object.get("processor")?.as_str()?;
    if !matches!(processor, "admx" | "preferences") {
        return None;
    }
    let scope = object.get("scope")?.as_str()?;
    if !matches!(scope, "user" | "computer") {
        return None;
    }
    let computer_target = nullable_id(object.get("computerTarget"))?;
    if scope == "computer" && computer_target.is_none() {
        return None;
    }
    Some(WindowsPolicy {
        id: id180(object.get("id")?)?,
        name: name.to_owned(),
        processor: processor.to_owned(),
        target_ou: id180(object.get("targetOu")?)?,
        security_group: nullable_id(object.get("securityGroup"))?,
        computer_target,
        scope: scope.to_owned(),
    })
}

/// `packageDefinition` parse (non-strict, retained parity).
pub fn parse_package_definition(value: &Value) -> Option<PackageDefinition> {
    let object = value.as_object()?;
    let name_raw = object.get("name")?.as_str()?.trim();
    if !(2..=160).contains(&chars(name_raw)) {
        return None;
    }
    let account = object.get("account")?.as_str()?;
    if !matches!(account, "local" | "univention" | "active_directory") {
        return None;
    }
    let connection_id = nullable_id(object.get("connectionId"))?;
    let grant_items = object.get("grants")?.as_array()?;
    if grant_items.len() > 20 {
        return None;
    }
    let grants: Vec<PolicyGrant> = grant_items
        .iter()
        .map(parse_policy_grant)
        .collect::<Option<Vec<_>>>()?;
    let group_ids = id_list(object.get("groupIds")?, 50)?;
    let directory_group_ids = match object.get("directoryGroupIds") {
        None => Vec::new(),
        Some(value) => id_list(value, 50)?,
    };
    let windows_policies = match object.get("windowsPolicies") {
        None => Vec::new(),
        Some(value) => {
            let items = value.as_array()?;
            if items.len() > 30 {
                return None;
            }
            items
                .iter()
                .map(parse_windows_policy)
                .collect::<Option<Vec<_>>>()?
        }
    };
    let task_items = object.get("tasks")?.as_array()?;
    if task_items.len() > 50 {
        return None;
    }
    let mut tasks = Vec::with_capacity(task_items.len());
    for item in task_items {
        let task = item.as_object()?;
        let kind = task.get("kind")?.as_str()?;
        if !matches!(
            kind,
            "equipment" | "drive" | "printer" | "directory" | "handover"
        ) {
            return None;
        }
        let label = task.get("label")?.as_str()?.trim();
        if !(2..=300).contains(&chars(label)) {
            return None;
        }
        tasks.push(PackageTask {
            kind: kind.to_owned(),
            label: label.to_owned(),
        });
    }
    // Untouched superRefine.
    if account != "local" && connection_id.is_none() {
        return None;
    }
    if (!directory_group_ids.is_empty() || !windows_policies.is_empty()) && connection_id.is_none()
    {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    if group_ids.iter().any(|id| !seen.insert(id.clone()))
        || directory_group_ids
            .iter()
            .any(|id| !seen.insert(format!("dir:{id}")))
    {
        return None;
    }
    Some(PackageDefinition {
        name: name_raw.to_owned(),
        account: account.to_owned(),
        connection_id,
        grants,
        group_ids,
        directory_group_ids,
        windows_policies,
        tasks,
    })
}

fn grant_json(grant: &PolicyGrant) -> String {
    let node = grant
        .scope_node_id
        .as_ref()
        .map_or_else(|| "null".to_owned(), |id| quoted(id));
    format!(
        "{{\"roleId\":{},\"expectedRoleRevision\":{},\"scopeKind\":{},\"scopeNodeId\":{},\"validUntil\":{}}}",
        quoted(&grant.role_id),
        grant.expected_role_revision,
        quoted(&grant.scope_kind),
        node,
        grant.valid_until,
    )
}

fn windows_policy_json(policy: &WindowsPolicy) -> String {
    let nullable = |value: &Option<String>| {
        value
            .as_ref()
            .map_or_else(|| "null".to_owned(), |id| quoted(id))
    };
    format!(
        "{{\"id\":{},\"name\":{},\"processor\":{},\"targetOu\":{},\"securityGroup\":{},\"computerTarget\":{},\"scope\":{}}}",
        quoted(&policy.id),
        quoted(&policy.name),
        quoted(&policy.processor),
        quoted(&policy.target_ou),
        nullable(&policy.security_group),
        nullable(&policy.computer_target),
        quoted(&policy.scope),
    )
}

/// Stored package definition JSON in retained schema order.
pub fn package_definition_json(definition: &PackageDefinition) -> String {
    let connection = definition
        .connection_id
        .as_ref()
        .map_or_else(|| "null".to_owned(), |id| quoted(id));
    let grants: Vec<String> = definition.grants.iter().map(grant_json).collect();
    let policies: Vec<String> = definition
        .windows_policies
        .iter()
        .map(windows_policy_json)
        .collect();
    let tasks: Vec<String> = definition
        .tasks
        .iter()
        .map(|task| {
            format!(
                "{{\"kind\":{},\"label\":{}}}",
                quoted(&task.kind),
                quoted(&task.label)
            )
        })
        .collect();
    format!(
        "{{\"name\":{},\"account\":{},\"connectionId\":{},\"grants\":[{}],\"groupIds\":{},\"directoryGroupIds\":{},\"windowsPolicies\":[{}],\"tasks\":[{}]}}",
        quoted(&definition.name),
        quoted(&definition.account),
        connection,
        grants.join(","),
        quoted_list(&definition.group_ids),
        quoted_list(&definition.directory_group_ids),
        policies.join(","),
        tasks.join(","),
    )
}

/// `packageInput` parse (non-strict, retained parity).
pub fn parse_package_input(body: &Value) -> Result<PackageInput, BusinessError> {
    let object = body.as_object().ok_or_else(package_validation)?;
    let id = match object.get("id") {
        None | Some(Value::Null) => None,
        Some(value) => Some(id180(value).ok_or_else(package_validation)?),
    };
    let expected_version = object
        .get("expectedVersion")
        .and_then(nonnegative)
        .ok_or_else(package_validation)?;
    let definition =
        parse_package_definition(object.get("definition").ok_or_else(package_validation)?)
            .ok_or_else(package_validation)?;
    let reason_raw = object
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(package_validation)?
        .trim();
    if !(3..=1000).contains(&chars(reason_raw)) {
        return Err(package_validation());
    }
    Ok(PackageInput {
        id,
        expected_version,
        definition,
        reason: reason_raw.to_owned(),
    })
}

pub fn package_input_json(input: &PackageInput) -> String {
    let id = input
        .id
        .as_ref()
        .map_or_else(String::new, |id| format!("\"id\":{},", quoted(id)));
    format!(
        "{{\"{}expectedVersion\":{},\"definition\":{},\"reason\":{}}}",
        id,
        input.expected_version,
        package_definition_json(&input.definition),
        quoted(&input.reason),
    )
}

/// Retained package/command payload pieces.
pub fn package_command_input_json(
    input: &PackageInput,
    publish: bool,
    token: Option<&Value>,
) -> String {
    let token = match token {
        None | Some(Value::Null) => "undefined".to_owned(),
        Some(value) => serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned()),
    };
    format!(
        "{{\"input\":{},\"publish\":{},\"token\":{}}}",
        package_input_json(input),
        publish,
        token,
    )
}

/// `people_access_packages` row (lock projection; definition as text).
#[derive(Clone, Debug, PartialEq)]
pub struct PackageCurrent {
    pub version: i64,
    pub published_revision: i64,
    pub definition_text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImpactPosition {
    pub id: String,
    pub title: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImpactPerson {
    pub id: String,
    pub version: i64,
    pub legal_name: String,
}

/// Retained preview token: sha256 of
/// `{company, input, current, impact}` (current definition embedded
/// as stored PG text; impact rows in retained column order).
pub fn package_preview_token(
    company_id: &str,
    input: &PackageInput,
    current: Option<&PackageCurrent>,
    positions: &[ImpactPosition],
    people: &[ImpactPerson],
    computers: &[String],
) -> String {
    let current_part = match current {
        Some(row) => format!(
            "{{\"version\":{},\"definition\":{}}}",
            row.version, row.definition_text
        ),
        None => "null".to_owned(),
    };
    let position_rows: Vec<String> = positions
        .iter()
        .map(|row| {
            format!(
                "{{\"id\":{},\"title\":{},\"version\":{}}}",
                quoted(&row.id),
                quoted(&row.title),
                row.version,
            )
        })
        .collect();
    let people_rows: Vec<String> = people
        .iter()
        .map(|row| {
            format!(
                "{{\"id\":{},\"version\":{},\"legal_name\":{}}}",
                quoted(&row.id),
                row.version,
                quoted(&row.legal_name),
            )
        })
        .collect();
    sha256_hex(&format!(
        "{{\"company\":{},\"input\":{},\"current\":{},\"impact\":{{\"positions\":[{}],\"people\":[{}],\"computers\":{}}}}}",
        quoted(company_id),
        package_input_json(input),
        current_part,
        position_rows.join(","),
        people_rows.join(","),
        quoted_list(computers),
    ))
}

/// Retained preview-token computers: snapshot policies then the
/// candidate definition's, first-seen order, computer targets only.
pub fn package_computers(
    snapshot_definitions: &[PackageDefinition],
    definition: &PackageDefinition,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |target: &Option<String>| {
        if let Some(target) = target
            && !out.contains(target)
        {
            out.push(target.clone());
        }
    };
    for snapshot in snapshot_definitions {
        for policy in &snapshot.windows_policies {
            push(&policy.computer_target);
        }
    }
    for policy in &definition.windows_policies {
        push(&policy.computer_target);
    }
    out
}

/// Retained result for `previewPackage`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PackagePreviewResult {
    pub token: String,
    #[serde(rename = "affectedPositions")]
    pub affected_positions: Vec<String>,
    #[serde(rename = "affectedPeople")]
    pub affected_people: Vec<String>,
    #[serde(rename = "affectedComputers")]
    pub affected_computers: Vec<String>,
}

/// Retained result for package draft/publish.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavePackageResult {
    pub id: String,
    pub version: i64,
    pub revision: i64,
}

// --- Position bind ---

#[derive(Clone, Debug, PartialEq)]
pub struct BindInput {
    pub position_id: String,
    pub package_id: String,
    pub revision: i64,
    pub expected_version: i64,
    pub preview_token: Option<String>,
}

fn bind_validation() -> BusinessError {
    validation("Use the exact position package fields with valid values.")
}

/// Handler bind schema parse (retained parity).
pub fn parse_bind(body: &Value) -> Result<BindInput, BusinessError> {
    let object = body.as_object().ok_or_else(bind_validation)?;
    let required = |key: &str| -> Result<String, BusinessError> {
        object
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(bind_validation)
    };
    let preview_token = match object.get("previewToken") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_str().ok_or_else(bind_validation)?.to_owned()),
    };
    Ok(BindInput {
        position_id: required("positionId")?,
        package_id: required("packageId")?,
        revision: object
            .get("revision")
            .and_then(positive)
            .ok_or_else(bind_validation)?,
        expected_version: object
            .get("expectedVersion")
            .and_then(positive)
            .ok_or_else(bind_validation)?,
        preview_token,
    })
}

pub fn bind_input_json(input: &BindInput) -> String {
    let token = input
        .preview_token
        .as_ref()
        .map_or_else(String::new, |token| {
            format!(",\"previewToken\":{}", quoted(token))
        });
    format!(
        "{{\"positionId\":{},\"packageId\":{},\"revision\":{},\"expectedVersion\":{}{}}}",
        quoted(&input.position_id),
        quoted(&input.package_id),
        input.revision,
        input.expected_version,
        token,
    )
}

/// `organization_positions` lock projection in DDL column order
/// (retained `SELECT *`; the bind token digest consumes the row).
#[derive(Clone, Debug, PartialEq)]
pub struct PositionRow {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub title: String,
    pub level_id: String,
    pub reports_to_position_id: Option<String>,
    pub is_ceo: i64,
    pub active: i64,
    pub version: i64,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub requirements: String,
}

fn nullable_json(value: &Option<String>) -> String {
    value
        .as_ref()
        .map_or_else(|| "null".to_owned(), |text| quoted(text))
}

pub fn position_row_json(row: &PositionRow) -> String {
    format!(
        "{{\"id\":{},\"company_id\":{},\"branch_id\":{},\"department_id\":{},\"title\":{},\"level_id\":{},\"reports_to_position_id\":{},\"is_ceo\":{},\"active\":{},\"version\":{},\"created_by\":{},\"created_at\":{},\"updated_at\":{},\"requirements\":{}}}",
        quoted(&row.id),
        quoted(&row.company_id),
        nullable_json(&row.branch_id),
        nullable_json(&row.department_id),
        quoted(&row.title),
        quoted(&row.level_id),
        nullable_json(&row.reports_to_position_id),
        row.is_ceo,
        row.active,
        row.version,
        quoted(&row.created_by),
        row.created_at,
        row.updated_at,
        quoted(&row.requirements),
    )
}

/// `people_package_revisions` published row (`SELECT r.*` projection).
#[derive(Clone, Debug, PartialEq)]
pub struct PublishedPackageRow {
    pub company_id: String,
    pub package_id: String,
    pub revision: i64,
    pub definition_text: String,
    pub created_by: String,
    pub created_at: i64,
}

pub fn published_package_json(row: &PublishedPackageRow) -> String {
    format!(
        "{{\"company_id\":{},\"package_id\":{},\"revision\":{},\"definition\":{},\"created_by\":{},\"created_at\":{}}}",
        quoted(&row.company_id),
        quoted(&row.package_id),
        row.revision,
        row.definition_text,
        quoted(&row.created_by),
        row.created_at,
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct BindPerson {
    pub legal_name: String,
    pub id: String,
    pub version: i64,
}

/// Retained bind token: sha256 of `{position, pkg, people}`.
pub fn bind_token(
    position: &PositionRow,
    pkg: &PublishedPackageRow,
    people: &[BindPerson],
) -> String {
    let people_rows: Vec<String> = people
        .iter()
        .map(|row| {
            format!(
                "{{\"legal_name\":{},\"id\":{},\"version\":{}}}",
                quoted(&row.legal_name),
                quoted(&row.id),
                row.version,
            )
        })
        .collect();
    sha256_hex(&format!(
        "{{\"position\":{},\"pkg\":{},\"people\":[{}]}}",
        position_row_json(position),
        published_package_json(pkg),
        people_rows.join(","),
    ))
}

/// Retained preview result for `bindPositionPackage(previewOnly)`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BindPreviewResult {
    pub token: String,
    pub people: Vec<String>,
    pub definition: Value,
}

/// Retained bind result.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BindResult {
    pub id: String,
    pub version: i64,
}

// --- Request-access facts ---

/// `people_lifecycle_cases` lock row (consumed columns; definition
/// as text for the engagement/readiness derivation).
#[derive(Clone, Debug, PartialEq)]
pub struct CaseRow {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub person_id: String,
    pub engagement_id: String,
    pub effective_at: i64,
    pub package_id: Option<String>,
    pub package_revision: Option<i64>,
    pub definition_text: String,
}

/// `people_payroll_rd_lifecycle_engagement_person` projection.
#[derive(Clone, Debug, PartialEq)]
pub struct EngagementRow {
    pub id: String,
    pub person_id: String,
    pub version: i64,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub position_id: Option<String>,
    pub level_id: Option<String>,
    pub manager_person_id: Option<String>,
    pub job_title: String,
    pub status: String,
    pub legal_name: String,
    pub user_id: Option<String>,
    pub person_status: String,
    pub start_date: String,
    pub end_date: Option<String>,
}

/// Retained result for `requestLifecycleAccess`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RequestAccessResult {
    pub id: String,
    pub reviews: Vec<String>,
}

/// Retained grant JSON (`grantInput` over the package grant with the
/// person user and case reason substituted, schema order).
pub fn access_grant_json(grant: &PolicyGrant, user_id: &str, reason: &str) -> String {
    let node = grant
        .scope_node_id
        .as_ref()
        .map_or_else(|| "null".to_owned(), |id| quoted(id));
    format!(
        "{{\"userId\":{},\"roleId\":{},\"expectedRoleRevision\":{},\"scopeKind\":{},\"scopeNodeId\":{},\"validUntil\":{},\"reason\":{}}}",
        quoted(user_id),
        quoted(&grant.role_id),
        grant.expected_role_revision,
        quoted(&grant.scope_kind),
        node,
        grant.valid_until,
        quoted(reason),
    )
}

// --- Final pay ---

#[derive(Clone, Debug, PartialEq)]
pub struct FinalPayInput {
    pub task_id: String,
    pub country_pack_id: Option<String>,
    pub expected_task_version: i64,
    pub pay_group_id: String,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub currency: String,
    pub reason: String,
}

fn final_pay_validation() -> BusinessError {
    validation("Use the exact final-pay fields with valid values.")
}

/// `finalPayPreparationSchema` parse (handler-side; currency is the
/// retained length-3 uppercase transform).
pub fn parse_final_pay(body: &Value) -> Result<FinalPayInput, BusinessError> {
    let object = body.as_object().ok_or_else(final_pay_validation)?;
    let required = |key: &str| -> Result<String, BusinessError> {
        object
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(final_pay_validation)
    };
    let date = |key: &str| -> Result<String, BusinessError> {
        let value = required(key)?;
        if valid_iso_date(&value) {
            Ok(value)
        } else {
            Err(final_pay_validation())
        }
    };
    let currency_raw = required("currency")?;
    if currency_raw.chars().count() != 3 {
        return Err(final_pay_validation());
    }
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(final_pay_validation)?
        .trim()
        .to_owned();
    if !(3..=2000).contains(&chars(&reason)) {
        return Err(final_pay_validation());
    }
    let country_pack_id = match object.get("countryPackId") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|text| !text.is_empty())
                .ok_or_else(final_pay_validation)?
                .to_owned(),
        ),
    };
    Ok(FinalPayInput {
        task_id: required("taskId")?,
        country_pack_id,
        expected_task_version: object
            .get("expectedTaskVersion")
            .and_then(positive)
            .ok_or_else(final_pay_validation)?,
        pay_group_id: required("payGroupId")?,
        period_start: date("periodStart")?,
        period_end: date("periodEnd")?,
        pay_date: date("payDate")?,
        currency: currency_raw.to_uppercase(),
        reason,
    })
}

pub fn final_pay_input_json(input: &FinalPayInput) -> String {
    let pack = input
        .country_pack_id
        .as_ref()
        .map_or_else(String::new, |id| {
            format!("\"countryPackId\":{},", quoted(id))
        });
    format!(
        "{{\"taskId\":{},{}expectedTaskVersion\":{},\"payGroupId\":{},\"periodStart\":{},\"periodEnd\":{},\"payDate\":{},\"currency\":{},\"reason\":{}}}",
        quoted(&input.task_id),
        pack,
        input.expected_task_version,
        quoted(&input.pay_group_id),
        quoted(&input.period_start),
        quoted(&input.period_end),
        quoted(&input.pay_date),
        quoted(&input.currency),
        quoted(&input.reason),
    )
}

/// `people_payroll_rd_payroll_final_pay_task` projection.
#[derive(Clone, Debug, PartialEq)]
pub struct FinalPayTaskRow {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub assignee_id: Option<String>,
    pub clearance_type: Option<String>,
    pub case_id: String,
    pub person_id: String,
    pub definition_text: String,
    pub engagement_id: String,
    pub pay_group_id: Option<String>,
    pub currency: String,
    pub end_date: Option<String>,
}

/// Statutory pack selection result (composition port).
#[derive(Clone, Debug, PartialEq)]
pub struct ThaiPackRow {
    pub id: String,
    pub record_version: i64,
    pub source_digest: String,
}

/// Retained result for `prepareFinalPay`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FinalPayResult {
    pub id: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "runId")]
    pub run_id: String,
    pub status: String,
    pub version: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn publish_round_trips_schema_order() {
        let input = parse_publish(&json!({
            "expectedVersion": 0,
            "name": "  Standard  ",
            "reason": "Seed template",
            "definition": {
                "onboardingTasks": ["Welcome"],
                "offboardingTasks": [],
                "attributes": [{
                    "key": "badge_id", "label": "Badge", "target": "person",
                    "type": "text", "ownerRole": "role-1"
                }]
            }
        }))
        .unwrap();
        assert_eq!(input.name, "Standard");
        let text = publish_input_json(&input);
        assert!(text.starts_with("{\"expectedVersion\":0,\"name\":\"Standard\""));
        assert!(
            field_config_json(&input.definition.attributes[0]).contains("\"ownerRole\":\"role-1\"")
        );
        assert!(!field_config_json(&input.definition.attributes[0]).contains("badge_id"));
    }

    #[test]
    fn package_parse_applies_defaults_and_refines() {
        let input = parse_package_input(&json!({
            "expectedVersion": 0,
            "reason": "Access recipe",
            "definition": {
                "name": "Engineer", "account": "local",
                "grants": [{"roleId": "r-1", "expectedRoleRevision": 2, "scopeKind": "holding", "scopeNodeId": null, "validUntil": 9999999999999_i64}],
                "groupIds": ["g-1"], "tasks": [{"kind": "equipment", "label": "Laptop"}]
            }
        }))
        .unwrap();
        assert_eq!(input.definition.connection_id, None);
        assert!(input.definition.directory_group_ids.is_empty());
        let stored = package_definition_json(&input.definition);
        assert!(stored.contains("\"connectionId\":null"));
        assert!(stored.contains("\"directoryGroupIds\":[]"));
        // Directory groups without a connection fail the refine.
        assert!(
            parse_package_input(&json!({
                "expectedVersion": 0, "reason": "Access recipe",
                "definition": {
                    "name": "Engineer", "account": "local",
                    "grants": [], "groupIds": [], "directoryGroupIds": ["d-1"], "tasks": []
                }
            }))
            .is_err()
        );
    }

    #[test]
    fn final_pay_currency_uppercases() {
        let input = parse_final_pay(&json!({
            "taskId": "t-1", "expectedTaskVersion": 3, "payGroupId": "pg-1",
            "periodStart": "2026-01-01", "periodEnd": "2026-01-31",
            "payDate": "2026-02-05", "currency": "thb", "reason": "Final settlement"
        }))
        .unwrap();
        assert_eq!(input.currency, "THB");
        assert!(
            parse_final_pay(&json!({
                "taskId": "t-1", "expectedTaskVersion": 3, "payGroupId": "pg-1",
                "periodStart": "2026-01-01", "periodEnd": "2026-01-31",
                "payDate": "2026-02-05", "currency": "TH", "reason": "Final settlement"
            }))
            .is_err()
        );
    }
}
