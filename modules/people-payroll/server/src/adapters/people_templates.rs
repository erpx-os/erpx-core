//! Holding template publish, adoption preview and adoption commands.
//!
//! The caller (composition) owns the serializable Holding transaction
//! and the authorizer admission; this adapter owns the retained
//! application order inside that transaction: iam receipt probe,
//! template lock/read, version and preview-token fences, attribute
//! role/group probes, attribute upserts and history, settings and
//! adoption writes, receipt and audit retention.

use crate::domain::people_templates::{
    attribute_role_invalid, company_scope_required, holding_required, iam_digest,
    idempotency_conflict, last_recovery_administrator, parse_definition, permission_required,
    preview_stamp, template_changed, template_field_in_use, template_field_incompatible,
    template_preview_changed, template_revision_changed, AdoptInput, AdoptResult,
    AttributeStampRow, PublishInput, PublishResult, SettingsStampRow, TemplateStampRow,
    ADOPT_MESSAGE, ADOPT_OPERATION, PUBLISH_OPERATION,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Map, Value};
use sqlx::{PgConnection, Row};
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;

pub type TemplatesFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Resolved command actor (composition builds it from the sealed
/// authorizer context; `permissions` is the admitted permission set).
#[derive(Clone, Debug)]
pub struct PeopleTemplateActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub holding_id: String,
    pub scope_kind: String,
    pub role_revision: i64,
    pub permissions: BTreeSet<String>,
}

impl PeopleTemplateActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.contains(permission)
    }

    pub fn require(&self, permission: &str) -> Result<(), BusinessError> {
        if self.has(permission) {
            Ok(())
        } else {
            Err(permission_required())
        }
    }
}

/// Identity-access attribute port. Reads mirror the lane-12 HTTP
/// bridge the TS adapter uses (own pool reads, outside the caller's
/// transaction); writes execute the identity write registry kinds on
/// the caller's connection (see REPORT decision L3).
pub trait PeopleTemplateAttributePort: Send + Sync {
    fn attributes<'a>(&'a self, company_id: &'a str)
        -> TemplatesFuture<'a, Vec<AttributeStampRow>>;
    fn active_role<'a>(&'a self, company_id: &'a str, role: &'a str) -> TemplatesFuture<'a, bool>;
    fn group_references<'a>(
        &'a self,
        company_id: &'a str,
        value: &'a str,
    ) -> TemplatesFuture<'a, bool>;
    fn upsert_attribute<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        id: &'a str,
        config_json: &'a str,
    ) -> TemplatesFuture<'a, ()>;
    fn attribute_history<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        id: &'a str,
        version: i64,
        config_json: &'a str,
        now: i64,
    ) -> TemplatesFuture<'a, ()>;
}

/// Retained iamCommand receipt/audit bond (composition executes the
/// control-read-plan kinds on the caller's connection):
/// pc_transaction_receipt, pc_transaction_receipt_record,
/// pc_recovery_authority_company and the iam audit write kind.
pub trait PeopleTemplateIamBond: Send + Sync {
    fn receipt<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        key: &'a str,
    ) -> TemplatesFuture<'a, Option<(String, Value)>>;
    fn recovery_exists<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        now: i64,
    ) -> TemplatesFuture<'a, bool>;
    fn record_receipt<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        key: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        digest: &'a str,
        result_json: &'a str,
        now: i64,
    ) -> TemplatesFuture<'a, ()>;
    fn record_audit<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        audit_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        assignment_id: &'a str,
        operation: &'a str,
        key: &'a str,
        audit_json: &'a str,
        now: i64,
    ) -> TemplatesFuture<'a, ()>;
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "PEOPLE_PAYROLL_TEMPLATES_UNAVAILABLE",
        "The Holding template service is unavailable.",
    )
}

/// Retained `scope()`: platform/holding gate first, then company
/// scope. The authorizer context is never platform-scoped on this
/// route, and its assignment scope must be holding scope here
/// (assertCompanyScope admits holding or platform only).
pub fn require_template_scope(actor: &PeopleTemplateActor) -> Result<(), BusinessError> {
    if actor.holding_id.is_empty() {
        return Err(holding_required());
    }
    if actor.scope_kind != "holding" {
        return Err(company_scope_required());
    }
    Ok(())
}

const SQL_LOCK_TEMPLATE: &str =
    "SELECT id,holding_id,version,name,definition::text definition_text,created_by,updated_at FROM people_holding_templates WHERE id=$1 AND holding_id=$2 FOR UPDATE";
const SQL_READ_TEMPLATE: &str =
    "SELECT id,holding_id,version,name,definition::text definition_text,created_by,updated_at FROM people_holding_templates WHERE id=$1 AND holding_id=$2";
const SQL_LOCK_SETTINGS: &str =
    "SELECT company_id,version,definition::text definition_text FROM people_lifecycle_settings WHERE company_id=$1 FOR UPDATE";
const SQL_UPDATE_TEMPLATE: &str =
    "UPDATE people_holding_templates SET version=version+1,name=$1,definition=$2,updated_at=$3 WHERE id=$4";
const SQL_INSERT_TEMPLATE: &str =
    "INSERT INTO people_holding_templates(id,holding_id,name,definition,created_by,updated_at) VALUES($1,$2,$3,$4,$5,$6)";
const SQL_UPDATE_SETTINGS: &str =
    "INSERT INTO people_lifecycle_settings(company_id,version,definition) VALUES($1,1,$2) ON CONFLICT(company_id) DO UPDATE SET version=people_lifecycle_settings.version+1,definition=excluded.definition";
const SQL_RECORD_ADOPTION: &str =
    "INSERT INTO people_template_adoptions(company_id,template_id,template_version,definition) VALUES($1,$2,$3,$4) ON CONFLICT(company_id,template_id) DO UPDATE SET template_version=excluded.template_version,version=people_template_adoptions.version+1,definition=excluded.definition";

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column).map_err(|_| unavailable())
}

fn definition_value(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let raw: Option<String> = row.try_get("definition_text").map_err(|_| unavailable())?;
    match raw {
        None => Ok(Value::Null),
        Some(text) => serde_json::from_str(&text).map_err(|_| unavailable()),
    }
}

fn template_row(row: &sqlx::postgres::PgRow) -> Result<TemplateStampRow, BusinessError> {
    Ok(TemplateStampRow {
        id: text(row, "id")?,
        holding_id: text(row, "holding_id")?,
        version: integer(row, "version")?,
        name: text(row, "name")?,
        definition: definition_value(row)?,
        created_by: text(row, "created_by")?,
        updated_at: integer(row, "updated_at")?,
    })
}

fn settings_row(row: &sqlx::postgres::PgRow) -> Result<SettingsStampRow, BusinessError> {
    Ok(SettingsStampRow {
        company_id: text(row, "company_id")?,
        version: integer(row, "version")?,
        definition: definition_value(row)?,
    })
}

fn audit_json(actor: &PeopleTemplateActor, payload_json: &str, result_json: &str) -> String {
    format!(
        "{{\"input\":{},\"result\":{},\"role\":{},\"scope\":{},\"roleRevision\":{}}}",
        payload_json,
        result_json,
        serde_json::to_string(&actor.role).unwrap_or_default(),
        serde_json::to_string(&actor.scope_kind).unwrap_or_default(),
        actor.role_revision,
    )
}

async fn receipt_prior<T: serde::de::DeserializeOwned>(
    bond: &dyn PeopleTemplateIamBond,
    connection: &mut PgConnection,
    actor: &PeopleTemplateActor,
    key: &str,
    operation: &str,
    payload_json: &str,
) -> Result<Option<T>, BusinessError> {
    let Some((hash, result)) = bond.receipt(connection, key).await? else {
        return Ok(None);
    };
    let digest = iam_digest(
        &actor.user_id,
        &actor.assignment_id,
        &actor.company_id,
        operation,
        payload_json,
    );
    if hash != digest {
        return Err(idempotency_conflict());
    }
    let parsed = serde_json::from_value(result).map_err(|_| unavailable())?;
    Ok(Some(parsed))
}

async fn retain_receipt(
    bond: &dyn PeopleTemplateIamBond,
    connection: &mut PgConnection,
    actor: &PeopleTemplateActor,
    key: &str,
    operation: &str,
    payload_json: &str,
    result_json: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let digest = iam_digest(
        &actor.user_id,
        &actor.assignment_id,
        &actor.company_id,
        operation,
        payload_json,
    );
    bond.record_receipt(
        connection,
        key,
        &actor.company_id,
        &actor.user_id,
        &digest,
        result_json,
        now,
    )
    .await?;
    let audit_id = uuid::Uuid::new_v4().to_string();
    bond.record_audit(
        connection,
        &audit_id,
        &actor.company_id,
        &actor.user_id,
        &actor.assignment_id,
        operation,
        key,
        &audit_json(actor, payload_json, result_json),
        now,
    )
    .await
}

async fn recovery_fence(
    bond: &dyn PeopleTemplateIamBond,
    connection: &mut PgConnection,
    actor: &PeopleTemplateActor,
    had_recovery: bool,
    now: i64,
) -> Result<(), BusinessError> {
    if had_recovery
        && !bond
            .recovery_exists(connection, &actor.company_id, now)
            .await?
    {
        return Err(last_recovery_administrator());
    }
    Ok(())
}

/// Retained publish perform step: lock the template row, compare the
/// locked version (missing row counts as 0), then update or insert.
pub async fn publish_holding_template(
    connection: &mut PgConnection,
    bond: &dyn PeopleTemplateIamBond,
    actor: &PeopleTemplateActor,
    input: &PublishInput,
    key: &str,
    now: i64,
) -> Result<PublishResult, BusinessError> {
    require_template_scope(actor)?;
    let payload_json = input.to_json();
    if let Some(prior) = receipt_prior::<PublishResult>(
        bond,
        connection,
        actor,
        key,
        PUBLISH_OPERATION,
        &payload_json,
    )
    .await?
    {
        return Ok(prior);
    }
    let had_recovery = bond
        .recovery_exists(connection, &actor.company_id, now)
        .await?;
    let id = input
        .id
        .clone()
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let locked = sqlx::query(SQL_LOCK_TEMPLATE)
        .bind(&id)
        .bind(&actor.holding_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let old_version = locked
        .as_ref()
        .map(|row| integer(row, "version"))
        .transpose()?
        .unwrap_or(0);
    if old_version != input.expected_version {
        return Err(template_changed());
    }
    let definition_json = input.definition.to_json();
    if locked.is_some() {
        sqlx::query(SQL_UPDATE_TEMPLATE)
            .bind(&input.name)
            .bind(&definition_json)
            .bind(now)
            .bind(&id)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
    } else {
        sqlx::query(SQL_INSERT_TEMPLATE)
            .bind(&id)
            .bind(&actor.holding_id)
            .bind(&input.name)
            .bind(&definition_json)
            .bind(&actor.user_id)
            .bind(now)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
    }
    let result = PublishResult {
        id: id.clone(),
        version: input.expected_version + 1,
    };
    recovery_fence(bond, connection, actor, had_recovery, now).await?;
    let result_json = serde_json::to_string(&result).unwrap_or_default();
    retain_receipt(
        bond,
        connection,
        actor,
        key,
        PUBLISH_OPERATION,
        &payload_json,
        &result_json,
        now,
    )
    .await?;
    Ok(result)
}

struct AdoptionImage {
    template: TemplateStampRow,
    definition: crate::domain::people_templates::TemplateDefinition,
    settings: Option<SettingsStampRow>,
    attributes: Vec<AttributeStampRow>,
    result: AdoptResult,
}

fn definition_object(row: &AttributeStampRow) -> Map<String, Value> {
    match &row.definition {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    }
}

fn old_options(row: &AttributeStampRow) -> Vec<String> {
    let object = definition_object(row);
    match object.get("options") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn old_field(row: &AttributeStampRow, key: &str) -> Option<String> {
    definition_object(row)
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Shared preview/adopt image load, in retained order: template read
/// and revision fence, definition parse, conditional iam.roles.manage
/// gate, settings lock row, attribute rows, stamp and result.
async fn load_adoption(
    connection: &mut PgConnection,
    attributes_port: &dyn PeopleTemplateAttributePort,
    actor: &PeopleTemplateActor,
    input: &AdoptInput,
) -> Result<AdoptionImage, BusinessError> {
    require_template_scope(actor)?;
    actor.require("organization.manage")?;
    let row = sqlx::query(SQL_READ_TEMPLATE)
        .bind(&input.template_id)
        .bind(&actor.holding_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let template = match row.as_ref().map(template_row).transpose()? {
        Some(template) if template.version == input.revision => template,
        _ => return Err(template_revision_changed()),
    };
    let definition = parse_definition(&template.definition)?;
    if !definition.attributes.is_empty() {
        actor.require("iam.roles.manage")?;
    }
    let settings_opt = sqlx::query(SQL_LOCK_SETTINGS)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let settings = settings_opt.as_ref().map(settings_row).transpose()?;
    let attributes = attributes_port.attributes(&actor.company_id).await?;
    let stamp = preview_stamp(&template, settings.as_ref(), &attributes);
    let result = AdoptResult {
        preview_token: stamp,
        onboarding_tasks: definition.onboarding_tasks.clone(),
        offboarding_tasks: definition.offboarding_tasks.clone(),
        attributes: definition
            .attributes
            .iter()
            .map(|field| field.label.clone())
            .collect(),
        message: ADOPT_MESSAGE.to_owned(),
    };
    Ok(AdoptionImage {
        template,
        definition,
        settings,
        attributes,
        result,
    })
}

/// Retained preview: the shared image load only. The caller runs it
/// on its transaction; no receipt, audit or write happens here (the
/// retained TS preview additionally wraps the reads in a
/// repeatable-read transaction that rolls back; see REPORT L4).
pub async fn preview_template_adoption(
    connection: &mut PgConnection,
    attributes_port: &dyn PeopleTemplateAttributePort,
    actor: &PeopleTemplateActor,
    input: &AdoptInput,
) -> Result<AdoptResult, BusinessError> {
    let image = load_adoption(connection, attributes_port, actor, input).await?;
    Ok(image.result)
}

/// Retained adopt: receipt probe, shared image load, preview-token
/// fence, per-field role/group/compatibility fences, attribute
/// upserts and history, settings update, adoption record, receipt
/// and audit retention.
pub async fn adopt_holding_template(
    connection: &mut PgConnection,
    bond: &dyn PeopleTemplateIamBond,
    attributes_port: &dyn PeopleTemplateAttributePort,
    actor: &PeopleTemplateActor,
    input: &AdoptInput,
    key: &str,
    now: i64,
) -> Result<AdoptResult, BusinessError> {
    require_template_scope(actor)?;
    actor.require("organization.manage")?;
    let payload_json = input.to_json();
    if let Some(prior) =
        receipt_prior::<AdoptResult>(bond, connection, actor, key, ADOPT_OPERATION, &payload_json)
            .await?
    {
        return Ok(prior);
    }
    let had_recovery = bond
        .recovery_exists(connection, &actor.company_id, now)
        .await?;
    let image = load_adoption(connection, attributes_port, actor, input).await?;
    if input.preview_token.as_deref() != Some(image.result.preview_token.as_str()) {
        return Err(template_preview_changed());
    }
    for field in &image.definition.attributes {
        let id = format!("template:{}:{}", image.template.id, field.key);
        let old = image.attributes.iter().find(|row| row.id == id);
        for role in field.roles() {
            if !attributes_port
                .active_role(&actor.company_id, &role)
                .await?
            {
                return Err(attribute_role_invalid());
            }
        }
        if let Some(old) = old {
            let options = old_options(old);
            if (field.archived || options != field.options)
                && attributes_port
                    .group_references(&actor.company_id, &format!("custom:{id}"))
                    .await?
            {
                return Err(template_field_in_use());
            }
            let incompatible = old_field(old, "type").as_deref() != Some(field.field_type.as_str())
                || old_field(old, "target").as_deref() != Some(field.target.as_str())
                || options.iter().any(|o| !field.options.contains(o));
            if incompatible {
                return Err(template_field_incompatible());
            }
        }
        let config_json = field.config_json();
        attributes_port
            .upsert_attribute(connection, &actor.company_id, &id, &config_json)
            .await?;
        let history_version = old.map(|row| row.version).unwrap_or(0) + 1;
        attributes_port
            .attribute_history(
                connection,
                &actor.company_id,
                &id,
                history_version,
                &config_json,
                now,
            )
            .await?;
    }
    let mut next = match image.settings.as_ref().map(|row| &row.definition) {
        Some(Value::Object(map)) => map.clone(),
        _ => {
            let mut map = Map::new();
            map.insert("itAssigneeId".to_owned(), Value::Null);
            map
        }
    };
    next.insert(
        "onboardingTasks".to_owned(),
        serde_json::to_value(&image.definition.onboarding_tasks).unwrap_or(Value::Null),
    );
    next.insert(
        "offboardingTasks".to_owned(),
        serde_json::to_value(&image.definition.offboarding_tasks).unwrap_or(Value::Null),
    );
    let next_json = Value::Object(next).to_string();
    sqlx::query(SQL_UPDATE_SETTINGS)
        .bind(&actor.company_id)
        .bind(&next_json)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    sqlx::query(SQL_RECORD_ADOPTION)
        .bind(&actor.company_id)
        .bind(&image.template.id)
        .bind(image.template.version)
        .bind(image.definition.to_json())
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let result = image.result;
    recovery_fence(bond, connection, actor, had_recovery, now).await?;
    let result_json = serde_json::to_string(&result).unwrap_or_default();
    retain_receipt(
        bond,
        connection,
        actor,
        key,
        ADOPT_OPERATION,
        &payload_json,
        &result_json,
        now,
    )
    .await?;
    Ok(result)
}
