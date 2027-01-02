use crate::supplementary_menu::supplementary_menu_postgres::PgSupplementaryMenu;
use crate::workspace::workspace_revision_postgres::PgWorkspaceRevision;
use crate::supplementary_menu::application_supplementary_menu::{StoredMenuSubmission, SupplementaryMenuPorts};
use crate::workspace::application_workspace_form::{
    WorkspaceFormEditInput, WorkspaceFormInput, WorkspaceFormSubmitInput, edit_workspace_form,
    submit_workspace_form, workspace_form_fields,
};
use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MAX_APPROVED_FIELDS, MenuDefinition, MenuDefinitionState, MenuField,
    MenuFieldKind, MenuSubmissionValue, ValidatedMenuSubmission, core_reference,
};
use crate::workspace::workspace_document::{DocumentNode, NodePropValue, WorkspaceDocument};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

pub type WorkspaceFormError = PgTransactionError<BusinessError>;

const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MONEY_WRITE_PERMISSION: &str = "agent.menu.money.write";
const RECORDS_WRITE_ALL_PERMISSION: &str = "agent.menu.records.write_all";

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceFormRequest {
    pub company_id: String,
    pub workspace_id: String,
    pub actor_id: String,
    pub form_id: Option<String>,
    pub expected_menu_version: i64,
    pub expected_document_version: i64,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceFormSubmitRequest {
    pub form: WorkspaceFormRequest,
    pub submission: Value,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceFormEditRequest {
    pub form: WorkspaceFormRequest,
    pub submission: Value,
    pub submission_id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReloadedAuthority {
    roles: BTreeSet<String>,
    money_write: bool,
    write_all_records: bool,
    placement_covered: bool,
}

#[derive(Clone)]
struct ReplayScope {
    company_id: String,
    actor_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    collection: String,
    version: i64,
    values: Value,
}

struct LockedSubmission {
    record: StoredMenuSubmission,
    collection: String,
}

struct ReloadedForm {
    document: WorkspaceDocument,
    menu: MenuDefinition,
    authority: ReloadedAuthority,
    approved_extension_fields: BTreeSet<String>,
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_FORM_INVALID", message)
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "WORKSPACE_FORM_NOT_FOUND",
        "No supplementary workspace form exists for this scope.",
    )
}

fn record_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENU_SUBMISSION_NOT_FOUND",
        "No editable supplementary menu submission exists for this menu.",
    )
}

fn actor_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_FORM_ACTOR_DENIED",
        "The actor is not an active Company member with a current role.",
    )
}

fn placement_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_FORM_PLACEMENT_DENIED",
        "The actor has no current assignment covering this placement.",
    )
}

fn menu_not_published() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_FORM_MENU_NOT_PUBLISHED",
        "Submit a supplementary workspace form only against a published menu version.",
    )
}

fn document_not_published() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_FORM_DOCUMENT_NOT_PUBLISHED",
        "Submit a supplementary workspace form only from a published workspace document version.",
    )
}

fn menu_version_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_FORM_MENU_VERSION_MISMATCH",
        "Submit a supplementary workspace form only against the current published menu version.",
    )
}

fn document_version_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_FORM_DOCUMENT_VERSION_MISMATCH",
        "Submit a supplementary workspace form only from the current workspace document version.",
    )
}

fn ambiguous_form() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_FORM_AMBIGUOUS",
        "Select an explicit supplementary workspace form by form id when the document contains multiple forms.",
    )
}

fn field_not_permitted() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
        "The submission includes a field that is not a permitted workspace form field for this record.",
    )
}

fn core_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_FORM_CORE_DENIED",
        "A supplementary workspace form may never edit a Core field.",
    )
}

fn relation_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_FORM_RELATION_UNAVAILABLE",
        "The supplementary workspace form relation cannot be established for this scope.",
    )
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT",
        "This submission was already recorded with different content.",
    )
}

fn stored_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_FORM_STORED_INVALID",
        "The stored supplementary workspace form is unavailable.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn require_request_valid(request: &WorkspaceFormRequest) -> Result<(), BusinessError> {
    let placement_valid = request.branch_id.is_some() == request.department_id.is_some()
        && request
            .branch_id
            .as_deref()
            .map_or(true, |value| bounded(value, 180))
        && request
            .department_id
            .as_deref()
            .map_or(true, |value| bounded(value, 180));
    let form_id_valid = request
        .form_id
        .as_deref()
        .map_or(true, |value| bounded(value, 180));
    if !bounded(&request.company_id, 180)
        || !bounded(&request.workspace_id, 180)
        || !bounded(&request.actor_id, 180)
        || !form_id_valid
        || !(1..=MAX_SAFE).contains(&request.expected_menu_version)
        || !(1..=MAX_SAFE).contains(&request.expected_document_version)
        || !placement_valid
    {
        return Err(invalid(
            "Provide a bounded supplementary workspace form request.",
        ));
    }
    Ok(())
}

fn require_trusted_actor(authority: &ReloadedAuthority) -> Result<(), BusinessError> {
    if authority.roles.is_empty() {
        return Err(actor_denied());
    }
    Ok(())
}

fn require_placement(
    request: &WorkspaceFormRequest,
    authority: &ReloadedAuthority,
) -> Result<(), BusinessError> {
    match (&request.branch_id, &request.department_id) {
        (None, None) => Ok(()),
        (Some(_), Some(_)) if authority.placement_covered => Ok(()),
        (Some(_), Some(_)) => Err(placement_denied()),
        _ => Err(invalid(
            "Provide a bounded supplementary workspace form request.",
        )),
    }
}

fn unapproved_registry() -> BusinessError {
    BusinessError::invalid(
        "MENU_DEFINITION_UNAPPROVED_FIELD",
        "A supplementary menu field is not an approved extension field.",
    )
}

fn require_stored_menu_shape(menu: &MenuDefinition) -> Result<(), BusinessError> {
    if menu.fields.len() > MAX_APPROVED_FIELDS {
        return Err(stored_invalid());
    }
    let mut seen = BTreeSet::new();
    for field in &menu.fields {
        if !seen.insert(field.extension_field.clone()) {
            return Err(stored_invalid());
        }
    }
    if ApprovedFields::new(seen.iter().cloned()).len() != seen.len() {
        return Err(stored_invalid());
    }
    Ok(())
}

fn resolve_approved_fields(
    approved_scope: Option<&(String, BTreeSet<String>)>,
    company_id: &str,
    menu: &MenuDefinition,
) -> Result<BTreeSet<String>, BusinessError> {
    require_stored_menu_shape(menu)?;
    let Some((registry_company, fields)) = approved_scope else {
        return Err(unapproved_registry());
    };
    if registry_company != company_id
        || registry_company != &menu.company_id
        || !bounded(registry_company, 180)
        || ApprovedFields::new(fields.iter().cloned()).len() != fields.len()
    {
        return Err(unapproved_registry());
    }
    let mut approved = BTreeSet::new();
    for field in &menu.fields {
        if !fields.contains(&field.extension_field) {
            return Err(unapproved_registry());
        }
        approved.insert(field.extension_field.clone());
    }
    Ok(approved)
}

fn require_fields(menu: &MenuDefinition, submission: &Value) -> Result<(), BusinessError> {
    let Some(object) = submission.as_object() else {
        return Err(invalid(
            "Provide a supplementary workspace form submission object.",
        ));
    };
    let registered: BTreeSet<&str> = menu
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    for key in object.keys() {
        if core_reference(key) {
            return Err(core_denied());
        }
        if !registered.contains(key.as_str()) {
            return Err(field_not_permitted());
        }
    }
    Ok(())
}

fn require_revisions(
    request: &WorkspaceFormRequest,
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
) -> Result<(), BusinessError> {
    if request.company_id != document.company_id
        || request.company_id != menu.company_id
        || document.menu_id != menu.id
    {
        return Err(not_found());
    }
    if menu.state != MenuDefinitionState::Published {
        return Err(menu_not_published());
    }
    if document.state != MenuDefinitionState::Published {
        return Err(document_not_published());
    }
    if request.expected_menu_version != menu.version {
        return Err(menu_version_mismatch());
    }
    if request.expected_document_version != document.version {
        return Err(document_version_mismatch());
    }
    Ok(())
}

fn require_record_scope(
    record: Option<&StoredMenuSubmission>,
    submission_id: i64,
    menu_version: i64,
    actor_id: &str,
    write_all_records: bool,
) -> Result<(), BusinessError> {
    let Some(record) = record else {
        return Err(record_not_found());
    };
    if record.id != submission_id || record.version != menu_version {
        return Err(record_not_found());
    }
    if !write_all_records && record.actor_id != actor_id {
        return Err(record_not_found());
    }
    Ok(())
}

fn placement_node(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    if value.is_empty() || value.chars().count() > 180 || value.chars().any(char::is_control) {
        return None;
    }
    Some(value.to_owned())
}

fn require_replay_payload(
    stored: &Value,
    submission: &Value,
    permitted: &[MenuField],
    menu_fields: &[MenuField],
) -> Result<(), BusinessError> {
    let (Some(stored), Some(incoming)) = (stored.as_object(), submission.as_object()) else {
        return Err(idempotency_conflict());
    };
    let mut names = BTreeSet::new();
    for field in permitted {
        if !names.insert(field.name.as_str()) {
            return Err(field_not_permitted());
        }
    }
    for (key, value) in incoming {
        if !value.is_null() && !names.contains(key.as_str()) {
            return Err(idempotency_conflict());
        }
    }
    let mut menu: BTreeMap<&str, &MenuField> = BTreeMap::new();
    for field in menu_fields {
        menu.entry(field.name.as_str()).or_insert(field);
    }
    let mut expected: BTreeMap<String, Value> = BTreeMap::new();
    let mut actual: BTreeMap<String, Value> = BTreeMap::new();
    for field in permitted {
        let source = menu.get(field.name.as_str()).copied();
        let required = source.map_or(field.required, |source| source.required);
        let fallback = source
            .map_or(field.default.as_ref(), |source| source.default.as_ref())
            .filter(|value| !value.is_null());
        let submitted = match incoming.get(&field.name) {
            Some(value) if !value.is_null() => Some(value.clone()),
            Some(_) => None,
            None if required => None,
            None => fallback.cloned(),
        };
        if let Some(value) = submitted {
            actual.insert(field.name.clone(), value);
        }
        if let Some(value) = stored.get(&field.name).filter(|value| !value.is_null()) {
            expected.insert(field.name.clone(), value.clone());
        }
    }
    if actual != expected {
        return Err(idempotency_conflict());
    }
    Ok(())
}

fn require_replay_scope(
    record: Option<&ReplayScope>,
    request: &WorkspaceFormRequest,
    collection: &str,
    menu_version: i64,
) -> Result<(), BusinessError> {
    let Some(record) = record else {
        return Ok(());
    };
    let same_tenant = record.company_id == request.company_id;
    let same_actor = record.actor_id == request.actor_id.trim();
    let same_placement = record.branch_id == placement_node(request.branch_id.as_deref())
        && record.department_id == placement_node(request.department_id.as_deref());
    if !same_tenant
        || !same_actor
        || !same_placement
        || record.collection != collection
        || record.version != menu_version
    {
        return Err(idempotency_conflict());
    }
    Ok(())
}

fn replay_value(field: &MenuField, value: &Value) -> Result<MenuSubmissionValue, BusinessError> {
    let typed = match field.kind {
        MenuFieldKind::Text => value
            .as_str()
            .map(|text| MenuSubmissionValue::Text(text.to_owned())),
        MenuFieldKind::Date => value
            .as_str()
            .map(|text| MenuSubmissionValue::Date(text.to_owned())),
        MenuFieldKind::Number => value.as_i64().map(MenuSubmissionValue::Number),
        MenuFieldKind::Money => value.as_i64().map(MenuSubmissionValue::Money),
        MenuFieldKind::Boolean => value.as_bool().map(MenuSubmissionValue::Boolean),
    };
    typed.ok_or_else(stored_invalid)
}

fn replay_receipt(
    replay: &ReplayScope,
    rechecked: &ReloadedForm,
    permitted: &[MenuField],
) -> Result<ValidatedMenuSubmission, BusinessError> {
    if replay.collection != rechecked.menu.storage.collection
        || replay.version != rechecked.menu.version
    {
        return Err(idempotency_conflict());
    }
    let Some(stored) = replay.values.as_object() else {
        return Err(stored_invalid());
    };
    let mut names = BTreeSet::new();
    let mut extensions = BTreeSet::new();
    for field in permitted {
        if !names.insert(field.name.as_str())
            || !extensions.insert(field.extension_field.as_str())
        {
            return Err(field_not_permitted());
        }
    }
    let mut values: BTreeMap<String, MenuSubmissionValue> = BTreeMap::new();
    let mut extension_values: BTreeMap<String, MenuSubmissionValue> = BTreeMap::new();
    for field in permitted {
        let Some(value) = stored.get(&field.name) else {
            continue;
        };
        if value.is_null() {
            continue;
        }
        let typed = replay_value(field, value)?;
        values.insert(field.name.clone(), typed.clone());
        extension_values.insert(field.extension_field.clone(), typed);
    }
    Ok(ValidatedMenuSubmission {
        menu_id: rechecked.menu.id.clone(),
        company_id: rechecked.menu.company_id.clone(),
        version: rechecked.menu.version,
        collection: rechecked.menu.storage.collection.clone(),
        values,
        extension_values,
    })
}

fn require_edit_gate(
    request: &WorkspaceFormRequest,
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    locked: Option<&LockedSubmission>,
    submission_id: i64,
    write_all_records: bool,
) -> Result<(), BusinessError> {
    require_revisions(request, document, menu)?;
    let Some(locked) = locked else {
        return Err(record_not_found());
    };
    if locked.collection != menu.storage.collection {
        return Err(record_not_found());
    }
    require_record_scope(
        Some(&locked.record),
        submission_id,
        menu.version,
        &request.actor_id,
        write_all_records,
    )
}

fn effective_field(node: &DocumentNode) -> Option<String> {
    node.field.clone().or_else(|| match node.props.get("field") {
        Some(NodePropValue::Text(text)) => Some(text.clone()),
        _ => None,
    })
}

fn collect_forms(nodes: &[DocumentNode], forms: &mut Vec<(String, BTreeSet<String>)>) {
    for node in nodes {
        if node.component == "menu_form" {
            let mut fields = BTreeSet::new();
            for child in &node.children {
                if child.component == "menu_field_value" && child.children.is_empty() {
                    if let Some(field) = effective_field(child) {
                        fields.insert(field);
                    }
                }
            }
            forms.push((node.id.clone(), fields));
        }
        collect_forms(&node.children, forms);
    }
}

fn collect_bound_fields(nodes: &[DocumentNode], bound: &mut BTreeSet<String>) {
    for node in nodes {
        if node.component == "menu_field_value" {
            if let Some(field) = effective_field(node) {
                bound.insert(field);
            }
        }
        collect_bound_fields(&node.children, bound);
    }
}

fn require_same_form(
    first: &Option<String>,
    second: &Option<String>,
) -> Result<(), BusinessError> {
    if first != second {
        return Err(ambiguous_form());
    }
    Ok(())
}

fn require_same_revision(
    first: &ReloadedForm,
    second: &ReloadedForm,
) -> Result<(), BusinessError> {
    if first.menu != second.menu {
        return Err(menu_version_mismatch());
    }
    if first.document != second.document {
        return Err(document_version_mismatch());
    }
    Ok(())
}

fn require_form_scope(
    request: &WorkspaceFormRequest,
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    submission: Option<&Value>,
) -> Result<Option<String>, BusinessError> {
    let mut forms = Vec::new();
    for page in &document.pages {
        collect_forms(&page.children, &mut forms);
    }
    let resolved = match &request.form_id {
        Some(form_id) => {
            if !bounded(form_id, 180) {
                return Err(invalid("Provide a bounded supplementary workspace form id."));
            }
            if forms.is_empty() {
                return Err(invalid(
                    "Provide a supplementary workspace form id only for a document with an explicit form.",
                ));
            }
            if !forms.iter().any(|(id, _)| id == form_id) {
                return Err(not_found());
            }
            Some(form_id.clone())
        }
        None => {
            if forms.len() > 1 {
                return Err(ambiguous_form());
            }
            None
        }
    };
    if let Some(object) = submission.and_then(Value::as_object) {
        let menu_fields: BTreeSet<&str> = menu
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        let selected = match &resolved {
            Some(form_id) => forms
                .iter()
                .find(|(id, _)| id == form_id)
                .map(|(_, fields)| fields),
            None => forms.first().map(|(_, fields)| fields),
        };
        if let Some(selected) = selected {
            for key in object.keys() {
                if !selected.contains(key) || !menu_fields.contains(key.as_str()) {
                    return Err(field_not_permitted());
                }
            }
        } else {
            let mut bound = BTreeSet::new();
            for page in &document.pages {
                collect_bound_fields(&page.children, &mut bound);
            }
            for key in object.keys() {
                if !bound.contains(key.as_str()) || !menu_fields.contains(key.as_str()) {
                    return Err(field_not_permitted());
                }
            }
        }
    }
    Ok(resolved)
}

fn trusted_input(
    request: &WorkspaceFormRequest,
    authority: &ReloadedAuthority,
    approved_extension_fields: &BTreeSet<String>,
) -> WorkspaceFormInput {
    WorkspaceFormInput {
        company_id: request.company_id.clone(),
        actor_id: request.actor_id.clone(),
        form_id: request.form_id.clone(),
        expected_menu_version: request.expected_menu_version,
        expected_document_version: request.expected_document_version,
        approved_extension_fields: approved_extension_fields.clone(),
        actor_roles: authority.roles.clone(),
        money_write: authority.money_write,
    }
}

fn require_relation_schema(
    fresh: Option<&MenuDefinition>,
    expected: &MenuDefinition,
) -> Result<(), BusinessError> {
    if fresh != Some(expected) {
        return Err(relation_unavailable());
    }
    Ok(())
}

pub struct PgWorkspaceForm<'c> {
    connection: &'c mut PgConnection,
    approved_scope: Option<(String, BTreeSet<String>)>,
}

impl<'c> PgWorkspaceForm<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self {
            connection,
            approved_scope: None,
        }
    }

    pub fn with_approved_fields(
        mut self,
        company_id: &str,
        fields: BTreeSet<String>,
    ) -> Self {
        self.approved_scope = Some((company_id.to_owned(), fields));
        self
    }

    async fn db_now(connection: &mut PgConnection) -> Result<i64, WorkspaceFormError> {
        let now: i64 =
            sqlx::query_scalar("SELECT floor(extract(epoch from clock_timestamp())*1000)::bigint")
                .fetch_one(&mut *connection)
                .await?;
        if !(1..=MAX_SAFE).contains(&now) {
            return Err(stored_invalid().into());
        }
        Ok(now)
    }

    async fn require_transaction(connection: &mut PgConnection) -> Result<(), WorkspaceFormError> {
        if !connection.is_in_transaction() {
            return Err(PersistenceError::new("WORKSPACE_FORM_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    async fn lock_workspace(
        connection: &mut PgConnection,
        company_id: &str,
        workspace_id: &str,
    ) -> Result<(), WorkspaceFormError> {
        let key = format!("workspace-document:{company_id}:{workspace_id}");
        sqlx::query("SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn lock_menu(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<(), WorkspaceFormError> {
        let key = format!("supplementary-menu:{company_id}:{menu_id}");
        sqlx::query("SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn locked_stored_submission(
        &mut self,
        company_id: &str,
        menu_id: &str,
        version: i64,
        submission_id: i64,
    ) -> Result<Option<LockedSubmission>, WorkspaceFormError> {
        Self::require_transaction(&mut *self.connection).await?;
        let row = sqlx::query(
            "SELECT id,menu_version,actor_id,branch_id,department_id,collection,values_json FROM public.erpx_menu_form_submissions WHERE company_id=$1 AND menu_id=$2 AND menu_version=$3 AND id=$4 FOR UPDATE",
        )
        .bind(company_id)
        .bind(menu_id)
        .bind(version)
        .bind(submission_id)
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let value: Value = row.try_get("values_json")?;
        let Some(object) = value.as_object() else {
            return Err(stored_invalid().into());
        };
        Ok(Some(LockedSubmission {
            record: StoredMenuSubmission {
                id: row.try_get("id")?,
                version: row.try_get("menu_version")?,
                actor_id: row.try_get("actor_id")?,
                branch_id: row.try_get("branch_id")?,
                department_id: row.try_get("department_id")?,
                values: object
                    .iter()
                    .map(|(name, item)| (name.clone(), item.clone()))
                    .collect(),
            },
            collection: row.try_get("collection")?,
        }))
    }

    async fn idempotency_scope(
        &mut self,
        company_id: &str,
        menu_id: &str,
        idempotency_key: &str,
    ) -> Result<Option<ReplayScope>, WorkspaceFormError> {
        Self::require_transaction(&mut *self.connection).await?;
        let row = sqlx::query(
            "SELECT company_id,actor_id,branch_id,department_id,collection,menu_version,values_json FROM public.erpx_menu_form_submissions WHERE company_id=$1 AND menu_id=$2 AND idempotency_key=$3 FOR UPDATE",
        )
        .bind(company_id)
        .bind(menu_id)
        .bind(idempotency_key)
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        Ok(Some(ReplayScope {
            company_id: row.try_get("company_id")?,
            actor_id: row.try_get("actor_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            collection: row.try_get("collection")?,
            version: row.try_get("menu_version")?,
            values: row.try_get("values_json")?,
        }))
    }

    async fn require_relation_target(
        &mut self,
        reloaded: &ReloadedForm,
    ) -> Result<(), WorkspaceFormError> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::lock_menu(
            &mut *self.connection,
            &reloaded.menu.company_id,
            &reloaded.menu.id,
        )
        .await?;
        let fresh = {
            let mut ports = PgSupplementaryMenu::new(&mut *self.connection);
            ports
                .published(&reloaded.menu.id, &reloaded.menu.company_id)
                .await?
        };
        require_relation_schema(fresh.as_ref(), &reloaded.menu)
            .map_err(WorkspaceFormError::from)?;
        Ok(())
    }

    async fn actor_has_permission(
        connection: &mut PgConnection,
        company_id: &str,
        actor_id: &str,
        now: i64,
        permission: &str,
    ) -> Result<bool, WorkspaceFormError> {
        let found: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
             AND public.iam_assignment_active(a.id,$3) AND public.iam_principal_active($2,$1,$3) \
             AND public.iam_role_allows(a.role,$1,$4))",
        )
        .bind(company_id)
        .bind(actor_id)
        .bind(now)
        .bind(permission)
        .fetch_one(&mut *connection)
        .await?;
        Ok(found)
    }

    async fn reload_authority(
        connection: &mut PgConnection,
        company_id: &str,
        actor_id: &str,
        now: i64,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> Result<ReloadedAuthority, WorkspaceFormError> {
        let member: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.iam_members m WHERE m.company_id=$1 AND m.user_id=$2 AND m.status='active')",
        )
        .bind(company_id)
        .bind(actor_id)
        .fetch_one(&mut *connection)
        .await?;
        if !member {
            return Err(actor_denied().into());
        }
        let rows = sqlx::query(
            "SELECT DISTINCT a.role FROM public.assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
             AND public.iam_assignment_active(a.id,$3) AND public.iam_principal_active($2,$1,$3)",
        )
        .bind(company_id)
        .bind(actor_id)
        .bind(now)
        .fetch_all(&mut *connection)
        .await?;
        let mut roles = BTreeSet::new();
        for row in rows {
            let role: String = row.try_get(0)?;
            if !bounded(&role, 64) {
                return Err(stored_invalid().into());
            }
            roles.insert(role);
        }
        if roles.is_empty() || roles.len() > 64 {
            return Err(actor_denied().into());
        }
        let money_write = Self::actor_has_permission(
            connection,
            company_id,
            actor_id,
            now,
            MONEY_WRITE_PERMISSION,
        )
        .await?;
        let write_all_records = Self::actor_has_permission(
            connection,
            company_id,
            actor_id,
            now,
            RECORDS_WRITE_ALL_PERMISSION,
        )
        .await?;
        let placement_covered = match (branch_id, department_id) {
            (Some(branch), Some(department)) => {
                sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM public.assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
                     AND public.iam_assignment_active(a.id,$3) AND public.iam_principal_active($2,$1,$3) \
                     AND (a.scope_kind='holding' \
                     OR a.scope_kind='branch' AND a.scope_node_id=$4 \
                     OR a.scope_kind='department' AND a.scope_node_id=$5 \
                     AND EXISTS(SELECT 1 FROM public.organization_nodes n WHERE n.id=$5 AND n.company_id=$1 \
                     AND n.kind='department' AND n.status='active' AND n.branch_id=$4)))",
                )
                .bind(company_id)
                .bind(actor_id)
                .bind(now)
                .bind(branch)
                .bind(department)
                .fetch_one(&mut *connection)
                .await?
            }
            _ => false,
        };
        Ok(ReloadedAuthority {
            roles,
            money_write,
            write_all_records,
            placement_covered,
        })
    }

    async fn reload_form(
        &mut self,
        request: &WorkspaceFormRequest,
    ) -> Result<ReloadedForm, WorkspaceFormError> {
        Self::require_transaction(&mut *self.connection).await?;
        require_request_valid(request).map_err(WorkspaceFormError::from)?;
        let now = Self::db_now(&mut *self.connection).await?;
        let authority = Self::reload_authority(
            &mut *self.connection,
            &request.company_id,
            &request.actor_id,
            now,
            request.branch_id.as_deref(),
            request.department_id.as_deref(),
        )
        .await?;
        require_trusted_actor(&authority).map_err(WorkspaceFormError::from)?;
        require_placement(request, &authority).map_err(WorkspaceFormError::from)?;
        Self::lock_workspace(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
        )
        .await?;
        let record = {
            let mut revisions = PgWorkspaceRevision::new(&mut *self.connection);
            revisions
                .active_revision(&request.company_id, &request.workspace_id)
                .await?
        };
        let Some(record) = record else {
            return Err(not_found().into());
        };
        let document = record.document;
        if document.company_id != request.company_id || document.id != request.workspace_id {
            return Err(stored_invalid().into());
        }
        Self::lock_menu(
            &mut *self.connection,
            &request.company_id,
            &document.menu_id,
        )
        .await?;
        let menu = {
            let mut ports = PgSupplementaryMenu::new(&mut *self.connection);
            ports
                .published(&document.menu_id, &request.company_id)
                .await?
        };
        let Some(menu) = menu else {
            return Err(not_found().into());
        };
        let approved_extension_fields = resolve_approved_fields(
            self.approved_scope.as_ref(),
            &request.company_id,
            &menu,
        )
        .map_err(WorkspaceFormError::from)?;
        let now = Self::db_now(&mut *self.connection).await?;
        let authority = Self::reload_authority(
            &mut *self.connection,
            &request.company_id,
            &request.actor_id,
            now,
            request.branch_id.as_deref(),
            request.department_id.as_deref(),
        )
        .await?;
        require_trusted_actor(&authority).map_err(WorkspaceFormError::from)?;
        require_placement(request, &authority).map_err(WorkspaceFormError::from)?;
        require_revisions(request, &document, &menu).map_err(WorkspaceFormError::from)?;
        Ok(ReloadedForm {
            document,
            menu,
            authority,
            approved_extension_fields,
        })
    }

    pub async fn fields(
        &mut self,
        request: &WorkspaceFormRequest,
    ) -> Result<Vec<MenuField>, WorkspaceFormError> {
        let reloaded = self.reload_form(request).await?;
        require_form_scope(request, &reloaded.document, &reloaded.menu, None)
            .map_err(WorkspaceFormError::from)?;
        let input = trusted_input(
            request,
            &reloaded.authority,
            &reloaded.approved_extension_fields,
        );
        workspace_form_fields(&reloaded.document, &reloaded.menu, &input)
            .map_err(WorkspaceFormError::from)
    }

    pub async fn submit(
        &mut self,
        request: &WorkspaceFormSubmitRequest,
    ) -> Result<ValidatedMenuSubmission, WorkspaceFormError> {
        let reloaded = self.reload_form(&request.form).await?;
        require_fields(&reloaded.menu, &request.submission).map_err(WorkspaceFormError::from)?;
        let first_form_id = require_form_scope(
            &request.form,
            &reloaded.document,
            &reloaded.menu,
            Some(&request.submission),
        )
        .map_err(WorkspaceFormError::from)?;
        self.require_relation_target(&reloaded).await?;
        let replay = self
            .idempotency_scope(
                &reloaded.menu.company_id,
                &reloaded.menu.id,
                &request.idempotency_key,
            )
            .await?;
        require_replay_scope(
            replay.as_ref(),
            &request.form,
            &reloaded.menu.storage.collection,
            reloaded.menu.version,
        )
        .map_err(WorkspaceFormError::from)?;
        let rechecked = self.reload_form(&request.form).await?;
        require_same_revision(&reloaded, &rechecked).map_err(WorkspaceFormError::from)?;
        let second_form_id = require_form_scope(
            &request.form,
            &rechecked.document,
            &rechecked.menu,
            Some(&request.submission),
        )
        .map_err(WorkspaceFormError::from)?;
        require_same_form(&first_form_id, &second_form_id)
            .map_err(WorkspaceFormError::from)?;
        if let Some(replay) = &replay {
            let permitted = workspace_form_fields(
                &rechecked.document,
                &rechecked.menu,
                &trusted_input(
                    &request.form,
                    &rechecked.authority,
                    &rechecked.approved_extension_fields,
                ),
            )
            .map_err(WorkspaceFormError::from)?;
            require_replay_payload(
                &replay.values,
                &request.submission,
                &permitted,
                &rechecked.menu.fields,
            )
            .map_err(WorkspaceFormError::from)?;
            return replay_receipt(replay, &rechecked, &permitted)
                .map_err(WorkspaceFormError::from);
        }
        let mut ports = PgSupplementaryMenu::new(&mut *self.connection);
        submit_workspace_form(
            &mut ports,
            &rechecked.document,
            &rechecked.menu,
            &WorkspaceFormSubmitInput {
                form: trusted_input(
                    &request.form,
                    &rechecked.authority,
                    &rechecked.approved_extension_fields,
                ),
                submission: request.submission.clone(),
                branch_id: request.form.branch_id.clone(),
                department_id: request.form.department_id.clone(),
                idempotency_key: request.idempotency_key.clone(),
            },
        )
        .await
    }

    pub async fn edit(
        &mut self,
        request: &WorkspaceFormEditRequest,
    ) -> Result<ValidatedMenuSubmission, WorkspaceFormError> {
        if request.submission_id < 1 {
            return Err(invalid("Provide a bounded supplementary menu submission edit.").into());
        }
        let reloaded = self.reload_form(&request.form).await?;
        let stored = {
            let mut ports = PgSupplementaryMenu::new(&mut *self.connection);
            ports
                .stored_submission_for_edit(
                    &reloaded.menu.id,
                    &request.form.company_id,
                    reloaded.menu.version,
                    request.submission_id,
                    Some(&request.form.actor_id),
                    reloaded.authority.write_all_records,
                    None,
                    None,
                )
                .await?
        };
        require_record_scope(
            stored.as_ref(),
            request.submission_id,
            reloaded.menu.version,
            &request.form.actor_id,
            reloaded.authority.write_all_records,
        )
        .map_err(WorkspaceFormError::from)?;
        require_fields(&reloaded.menu, &request.submission).map_err(WorkspaceFormError::from)?;
        let first_form_id = require_form_scope(
            &request.form,
            &reloaded.document,
            &reloaded.menu,
            Some(&request.submission),
        )
        .map_err(WorkspaceFormError::from)?;
        let rechecked = self.reload_form(&request.form).await?;
        let locked = self
            .locked_stored_submission(
                &request.form.company_id,
                &rechecked.menu.id,
                rechecked.menu.version,
                request.submission_id,
            )
            .await?;
        require_edit_gate(
            &request.form,
            &rechecked.document,
            &rechecked.menu,
            locked.as_ref(),
            request.submission_id,
            rechecked.authority.write_all_records,
        )
        .map_err(WorkspaceFormError::from)?;
        require_fields(&rechecked.menu, &request.submission).map_err(WorkspaceFormError::from)?;
        let second_form_id = require_form_scope(
            &request.form,
            &rechecked.document,
            &rechecked.menu,
            Some(&request.submission),
        )
        .map_err(WorkspaceFormError::from)?;
        require_same_form(&first_form_id, &second_form_id)
            .map_err(WorkspaceFormError::from)?;
        self.require_relation_target(&rechecked).await?;
        let mut ports = PgSupplementaryMenu::new(&mut *self.connection);
        edit_workspace_form(
            &mut ports,
            &rechecked.document,
            &rechecked.menu,
            &WorkspaceFormEditInput {
                form: trusted_input(
                    &request.form,
                    &rechecked.authority,
                    &rechecked.approved_extension_fields,
                ),
                submission: request.submission.clone(),
                submission_id: request.submission_id,
                write_all_records: rechecked.authority.write_all_records,
            },
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::domain_supplementary_menu::{MenuFieldKind, MenuStorageBinding};
    use serde_json::json;
    use std::collections::BTreeMap;

    fn authority(
        roles: &[&str],
        money_write: bool,
        write_all_records: bool,
        placement_covered: bool,
    ) -> ReloadedAuthority {
        ReloadedAuthority {
            roles: roles.iter().map(|role| role.to_string()).collect(),
            money_write,
            write_all_records,
            placement_covered,
        }
    }

    fn request() -> WorkspaceFormRequest {
        WorkspaceFormRequest {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            actor_id: "editor-1".to_owned(),
            form_id: None,
            expected_menu_version: 1,
            expected_document_version: 1,
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("department-1".to_owned()),
        }
    }

    fn field(extension: &str) -> MenuField {
        MenuField {
            name: extension.replace('.', "_"),
            label: extension.to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: extension.to_owned(),
        }
    }

    fn menu() -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: Vec::new(),
        }
    }

    fn document() -> WorkspaceDocument {
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            menu_id: "menu-shift-record".to_owned(),
            pages: Vec::new(),
        }
    }

    fn form_document(forms: &[(&str, &[&str])]) -> WorkspaceDocument {
        let mut doc = document();
        doc.pages = vec![crate::workspace::workspace_document::PageDocument {
            id: "page-main".to_owned(),
            title: "Main".to_owned(),
            route: "ext/shift-record".to_owned(),
            children: forms
                .iter()
                .map(|(id, fields)| DocumentNode {
                    id: id.to_string(),
                    component: "menu_form".to_owned(),
                    field: None,
                    label: None,
                    text: None,
                    props: BTreeMap::new(),
                    children: fields
                        .iter()
                        .map(|field| DocumentNode {
                            id: format!("node-{field}"),
                            component: "menu_field_value".to_owned(),
                            field: Some(field.to_string()),
                            label: None,
                            text: None,
                            props: BTreeMap::new(),
                            children: Vec::new(),
                        })
                        .collect(),
                })
                .collect(),
        }];
        doc
    }

    fn approved_scope(
        company_id: &str,
        fields: &[&str],
    ) -> Option<(String, BTreeSet<String>)> {
        Some((
            company_id.to_owned(),
            fields.iter().map(|field| field.to_string()).collect(),
        ))
    }

    fn stored(actor_id: &str) -> StoredMenuSubmission {
        StoredMenuSubmission {
            id: 7,
            version: 1,
            actor_id: actor_id.to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("department-1".to_owned()),
            values: BTreeMap::new(),
        }
    }

    fn locked(record: StoredMenuSubmission, collection: &str) -> LockedSubmission {
        LockedSubmission {
            record,
            collection: collection.to_owned(),
        }
    }

    fn reloaded_form() -> ReloadedForm {
        ReloadedForm {
            document: document(),
            menu: menu(),
            authority: authority(&["staff"], false, false, true),
            approved_extension_fields: BTreeSet::new(),
        }
    }

    fn replay_scope(values: Value) -> ReplayScope {
        ReplayScope {
            company_id: "company".to_owned(),
            actor_id: "editor-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("department-1".to_owned()),
            collection: "ext_shift_records".to_owned(),
            version: 1,
            values,
        }
    }

    #[test]
    fn placement_rejects_uncovered_branch_department_claim() {
        let uncovered = authority(&["staff"], false, false, false);
        let err = require_placement(&request(), &uncovered).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_PLACEMENT_DENIED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        let covered = authority(&["staff"], false, false, true);
        require_placement(&request(), &covered).unwrap();
        let mut none = request();
        none.branch_id = None;
        none.department_id = None;
        require_placement(&none, &uncovered).unwrap();
        let mut partial = request();
        partial.department_id = None;
        let err = require_placement(&partial, &covered).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
    }

    #[test]
    fn narrowed_registry_rejects_unchanged_published_menu() {
        let mut registered = menu();
        registered.fields = vec![field("shift.note"), field("shift.hours")];
        let narrowed = approved_scope("company", &["shift.note"]);
        let err = resolve_approved_fields(narrowed.as_ref(), "company", &registered)
            .unwrap_err();
        assert_eq!(err.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        assert_eq!(registered.state, MenuDefinitionState::Published);
        assert_eq!(registered.fields.len(), 2);
        let full = approved_scope(
            "company",
            &["shift.extra", "shift.hours", "shift.note"],
        );
        assert_eq!(
            resolve_approved_fields(full.as_ref(), "company", &registered).unwrap(),
            BTreeSet::from(["shift.hours".to_owned(), "shift.note".to_owned(),])
        );
    }

    #[test]
    fn cached_approval_for_field_removed_before_write_is_not_forwarded() {
        let drafted = approved_scope("company", &["shift.hours", "shift.note"]);
        let mut drafted_menu = menu();
        drafted_menu.fields = vec![field("shift.note"), field("shift.hours")];
        assert_eq!(
            resolve_approved_fields(drafted.as_ref(), "company", &drafted_menu).unwrap(),
            BTreeSet::from(["shift.hours".to_owned(), "shift.note".to_owned(),])
        );
        let mut written_menu = menu();
        written_menu.fields = vec![field("shift.note")];
        assert_eq!(
            resolve_approved_fields(drafted.as_ref(), "company", &written_menu).unwrap(),
            BTreeSet::from(["shift.note".to_owned(),])
        );
        let err = require_fields(&written_menu, &json!({"shift_hours": 1})).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        assert_eq!(
            resolve_approved_fields(drafted.as_ref(), "company", &menu()).unwrap(),
            BTreeSet::new()
        );
    }

    #[test]
    fn absent_registry_scope_grants_no_extension_fields() {
        let mut registered = menu();
        registered.fields = vec![field("shift.note"), field("shift.hours")];
        let err = resolve_approved_fields(None, "company", &registered).unwrap_err();
        assert_eq!(err.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        let err = resolve_approved_fields(None, "company", &menu()).unwrap_err();
        assert_eq!(err.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        let empty = approved_scope("company", &[]);
        assert_eq!(
            resolve_approved_fields(empty.as_ref(), "company", &menu()).unwrap(),
            BTreeSet::new()
        );
    }

    #[test]
    fn forged_registry_scope_is_rejected() {
        let mut registered = menu();
        registered.fields = vec![field("shift.note"), field("shift.hours")];
        for scope in [
            approved_scope("other-company", &["shift.hours", "shift.note"]),
            approved_scope("company", &["shift.hours", "shift.note", "core.salary"]),
            approved_scope("company", &["Shift Note!"]),
            approved_scope("", &["shift.hours", "shift.note"]),
        ] {
            let err =
                resolve_approved_fields(scope.as_ref(), "company", &registered).unwrap_err();
            assert_eq!(err.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
            assert_eq!(err.kind, FailureKind::InvalidInput);
        }
        let oversize: BTreeSet<String> = (0..=MAX_APPROVED_FIELDS)
            .map(|index| format!("shift.field{index}"))
            .collect();
        let oversize_scope = Some(("company".to_owned(), oversize));
        let err = resolve_approved_fields(
            oversize_scope.as_ref(),
            "company",
            &registered,
        )
        .unwrap_err();
        assert_eq!(err.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        let full = approved_scope("company", &["shift.hours", "shift.note"]);
        let mut foreign_menu = registered.clone();
        foreign_menu.company_id = "other-company".to_owned();
        let err =
            resolve_approved_fields(full.as_ref(), "company", &foreign_menu).unwrap_err();
        assert_eq!(err.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert_eq!(err.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn trusted_actor_rejects_missing_current_role() {
        let err = require_trusted_actor(&authority(&[], true, true, false)).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_ACTOR_DENIED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        require_trusted_actor(&authority(&["staff"], false, false, false)).unwrap();
    }

    #[test]
    fn revisions_reject_stale_menu_and_document_versions() {
        let mut stale_menu = request();
        stale_menu.expected_menu_version = 2;
        let err = require_revisions(&stale_menu, &document(), &menu()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        let mut stale_document = request();
        stale_document.expected_document_version = 2;
        let err = require_revisions(&stale_document, &document(), &menu()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_DOCUMENT_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        require_revisions(&request(), &document(), &menu()).unwrap();
    }

    #[test]
    fn revisions_reject_unpublished_and_foreign_scope() {
        let mut draft_menu = menu();
        draft_menu.state = MenuDefinitionState::Draft;
        let err = require_revisions(&request(), &document(), &draft_menu).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_NOT_PUBLISHED");
        let mut draft_document = document();
        draft_document.state = MenuDefinitionState::Draft;
        let err = require_revisions(&request(), &draft_document, &menu()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_DOCUMENT_NOT_PUBLISHED");
        let mut foreign = document();
        foreign.company_id = "other-company".to_owned();
        let err = require_revisions(&request(), &foreign, &menu()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
        let mut other_menu = document();
        other_menu.menu_id = "menu-other".to_owned();
        let err = require_revisions(&request(), &other_menu, &menu()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_NOT_FOUND");
    }

    #[test]
    fn record_scope_accepts_owner_and_write_all_only() {
        let own = stored("editor-1");
        require_record_scope(Some(&own), 7, 1, "editor-1", false).unwrap();
        let foreign = stored("colleague-1");
        require_record_scope(Some(&foreign), 7, 1, "editor-1", true).unwrap();
        let err = require_record_scope(Some(&foreign), 7, 1, "editor-1", false).unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
    }

    #[test]
    fn record_scope_denies_foreign_stale_and_missing_records() {
        let foreign = stored("colleague-1");
        let err = require_record_scope(Some(&foreign), 7, 1, "editor-1", false).unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
        let own = stored("editor-1");
        let err = require_record_scope(Some(&own), 8, 1, "editor-1", true).unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
        let mut stale = stored("editor-1");
        stale.version = 2;
        let err = require_record_scope(Some(&stale), 7, 1, "editor-1", true).unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
        let err = require_record_scope(None, 7, 1, "editor-1", true).unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
    }

    #[test]
    fn request_validation_rejects_unbounded_and_partial_placement() {
        require_request_valid(&request()).unwrap();
        let mut blank_actor = request();
        blank_actor.actor_id = "  ".to_owned();
        let err = require_request_valid(&blank_actor).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
        let mut stale = request();
        stale.expected_menu_version = 0;
        let err = require_request_valid(&stale).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
        let mut oversize_placement = request();
        oversize_placement.branch_id = Some("b".repeat(181));
        let err = require_request_valid(&oversize_placement).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
        let mut partial = request();
        partial.department_id = None;
        let err = require_request_valid(&partial).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
        let mut partial_other = request();
        partial_other.branch_id = None;
        let err = require_request_valid(&partial_other).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
    }

    #[test]
    fn stored_menu_shape_rejects_overflow_duplicate_and_forged_bindings() {
        let mut duplicate = menu();
        duplicate.fields = vec![field("shift.note"), field("shift.note")];
        let scope = approved_scope("company", &["shift.note"]);
        let err =
            resolve_approved_fields(scope.as_ref(), "company", &duplicate).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_STORED_INVALID");
        assert_eq!(err.kind, FailureKind::Unavailable);
        for extension in ["core.salary", "Shift Note!", ""] {
            let mut forged = menu();
            forged.fields = vec![field(extension)];
            let scope = approved_scope("company", &[extension]);
            let err =
                resolve_approved_fields(scope.as_ref(), "company", &forged).unwrap_err();
            assert_eq!(err.code, "WORKSPACE_FORM_STORED_INVALID");
            assert_eq!(err.kind, FailureKind::Unavailable);
        }
        let mut overflow = menu();
        overflow.fields = (0..=MAX_APPROVED_FIELDS)
            .map(|index| field(&format!("shift.field{index}")))
            .collect();
        let full: BTreeSet<String> = overflow
            .fields
            .iter()
            .map(|item| item.extension_field.clone())
            .collect();
        let full_scope = Some(("company".to_owned(), full));
        let err = resolve_approved_fields(
            full_scope.as_ref(),
            "company",
            &overflow,
        )
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_STORED_INVALID");
        assert_eq!(err.kind, FailureKind::Unavailable);
    }

    #[test]
    fn submission_rejects_forged_unregistered_and_core_fields() {
        let mut registered = menu();
        registered.fields = vec![field("shift.note"), field("shift.hours")];
        require_fields(&registered, &json!({"shift_note": "hello"})).unwrap();
        require_fields(&registered, &json!({})).unwrap();
        let err = require_fields(&registered, &json!({"ghost": 1})).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        let err = require_fields(&registered, &json!({"core_salary": 1})).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_CORE_DENIED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        let err = require_fields(&registered, &json!(["shift_note"])).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
    }

    #[test]
    fn edit_gate_rejects_stale_revoked_revision_and_transferred_row() {
        let owned = locked(stored("editor-1"), "ext_shift_records");
        require_edit_gate(&request(), &document(), &menu(), Some(&owned), 7, false).unwrap();
        let mut stale_document = request();
        stale_document.expected_document_version = 2;
        let err = require_edit_gate(
            &stale_document,
            &document(),
            &menu(),
            Some(&owned),
            7,
            false,
        )
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_DOCUMENT_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        let mut revoked_menu = menu();
        revoked_menu.state = MenuDefinitionState::Draft;
        let err = require_edit_gate(
            &request(),
            &document(),
            &revoked_menu,
            Some(&owned),
            7,
            false,
        )
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_NOT_PUBLISHED");
        let mut transferred_record = stored("colleague-1");
        transferred_record.department_id = Some("department-2".to_owned());
        let transferred = locked(transferred_record, "ext_shift_records");
        let err = require_edit_gate(
            &request(),
            &document(),
            &menu(),
            Some(&transferred),
            7,
            false,
        )
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
        let err =
            require_edit_gate(&request(), &document(), &menu(), None, 7, true).unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
        require_edit_gate(&request(), &document(), &menu(), Some(&owned), 7, false).unwrap();
    }

    #[test]
    fn edit_gate_denies_same_placement_colleague_and_accepts_owner_write_all() {
        let colleague = locked(stored("colleague-1"), "ext_shift_records");
        let err = require_edit_gate(&request(), &document(), &menu(), Some(&colleague), 7, false)
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
        require_edit_gate(&request(), &document(), &menu(), Some(&colleague), 7, true).unwrap();
        let owned = locked(stored("editor-1"), "ext_shift_records");
        require_edit_gate(&request(), &document(), &menu(), Some(&owned), 7, false).unwrap();
    }

    #[test]
    fn edit_gate_rejects_row_left_in_another_collection_after_rollback() {
        let rolled_back = locked(stored("editor-1"), "ext_other_records");
        for write_all_records in [false, true] {
            let err = require_edit_gate(
                &request(),
                &document(),
                &menu(),
                Some(&rolled_back),
                7,
                write_all_records,
            )
            .unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
            assert_eq!(err.kind, FailureKind::NotFound);
        }
        let owned = locked(stored("editor-1"), "ext_shift_records");
        require_edit_gate(&request(), &document(), &menu(), Some(&owned), 7, false).unwrap();
    }

    #[test]
    fn authorized_ordinary_form_passes_fields_and_relation_free_schema() {
        let mut registered = menu();
        registered.fields = vec![field("shift.note"), field("shift.hours")];
        require_fields(&registered, &json!({"shift_note": "hello"})).unwrap();
        require_fields(&registered, &json!({"shift_hours": 1})).unwrap();
        require_relation_schema(Some(&registered), &registered).unwrap();
        require_relation_schema(Some(&menu()), &menu()).unwrap();
    }

    #[test]
    fn relation_schema_denies_missing_or_changed_published_menu() {
        let err = require_relation_schema(None, &menu()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_RELATION_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Unavailable);
        let mut changed = menu();
        changed.version = 2;
        let err = require_relation_schema(Some(&changed), &menu()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_RELATION_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Unavailable);
        let mut retitled = menu();
        retitled.title = "Other record".to_owned();
        let err = require_relation_schema(Some(&retitled), &menu()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_RELATION_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Unavailable);
    }

    #[test]
    fn trusted_input_carries_exact_requested_form_and_reloaded_authority() {
        let approved = BTreeSet::from(["shift.note".to_owned()]);
        let mut requested = request();
        requested.form_id = Some("form-a".to_owned());
        let input = trusted_input(
            &requested,
            &authority(&["staff"], false, false, true),
            &approved,
        );
        assert_eq!(input.form_id.as_deref(), Some("form-a"));
        assert_eq!(input.company_id, "company");
        assert_eq!(input.actor_id, "editor-1");
        assert_eq!(input.actor_roles, BTreeSet::from(["staff".to_owned()]));
        assert!(!input.money_write);
        assert_eq!(input.approved_extension_fields, approved);
        let denied = trusted_input(&request(), &authority(&[], false, false, false), &approved);
        assert_eq!(denied.form_id, None);
        assert!(denied.actor_roles.is_empty());
        assert!(!denied.money_write);
    }

    #[test]
    fn relation_schema_rejects_altered_fields() {
        let mut expected = menu();
        expected.fields = vec![field("shift.note")];
        let mut altered = menu();
        altered.fields = vec![field("shift.hours")];
        let err = require_relation_schema(Some(&altered), &expected).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_RELATION_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Unavailable);
        let mut added = expected.clone();
        added.fields.push(field("shift.hours"));
        let err = require_relation_schema(Some(&added), &expected).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_RELATION_UNAVAILABLE");
    }

    #[test]
    fn form_scope_carries_exact_requested_form_for_valid_submit_and_edit() {
        let mut registered = menu();
        registered.fields = vec![field("shift.note"), field("shift.hours")];
        assert_eq!(
            require_form_scope(&request(), &document(), &registered, None).unwrap(),
            None
        );
        let single = form_document(&[("form-a", &["shift_note"])]);
        let mut single_request = request();
        single_request.form_id = Some("form-a".to_owned());
        assert_eq!(
            require_form_scope(
                &single_request,
                &single,
                &registered,
                Some(&json!({"shift_note": "x"})),
            )
            .unwrap(),
            Some("form-a".to_owned())
        );
        assert_eq!(
            require_form_scope(&request(), &single, &registered, None).unwrap(),
            None
        );
        let multi = form_document(&[
            ("form-a", &["shift_note"]),
            ("form-b", &["shift_hours"]),
        ]);
        let mut form_b = request();
        form_b.form_id = Some("form-b".to_owned());
        assert_eq!(
            require_form_scope(
                &form_b,
                &multi,
                &registered,
                Some(&json!({"shift_hours": 1})),
            )
            .unwrap(),
            Some("form-b".to_owned())
        );
        let approved = BTreeSet::from(["shift.note".to_owned(), "shift.hours".to_owned()]);
        let input = trusted_input(
            &form_b,
            &authority(&["staff"], false, false, true),
            &approved,
        );
        assert_eq!(input.form_id.as_deref(), Some("form-b"));
    }

    #[test]
    fn form_scope_rejects_cross_form_unknown_and_legacy_form_writes() {
        let mut registered = menu();
        registered.fields = vec![field("shift.note"), field("shift.hours")];
        let multi = form_document(&[
            ("form-a", &["shift_note"]),
            ("form-b", &["shift_hours"]),
        ]);
        let mut form_b = request();
        form_b.form_id = Some("form-b".to_owned());
        let err = require_form_scope(
            &form_b,
            &multi,
            &registered,
            Some(&json!({"shift_note": "x"})),
        )
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        let mut ghost = request();
        ghost.form_id = Some("form-ghost".to_owned());
        let err = require_form_scope(
            &ghost,
            &multi,
            &registered,
            Some(&json!({"shift_hours": 1})),
        )
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
        let mut legacy_form = request();
        legacy_form.form_id = Some("form-a".to_owned());
        let err =
            require_form_scope(&legacy_form, &document(), &registered, None).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
        let mut blank = request();
        blank.form_id = Some("  ".to_owned());
        let err = require_form_scope(&blank, &multi, &registered, None).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
    }

    #[test]
    fn form_scope_never_infers_a_form_for_multiple_forms() {
        let mut registered = menu();
        registered.fields = vec![field("shift.note"), field("shift.hours")];
        let multi = form_document(&[
            ("form-a", &["shift_note"]),
            ("form-b", &["shift_hours"]),
        ]);
        for submission in [
            None,
            Some(json!({})),
            Some(json!({"shift_hours": 1})),
            Some(json!({"shift_note": "x", "shift_hours": 1})),
        ] {
            let err =
                require_form_scope(&request(), &multi, &registered, submission.as_ref())
                    .unwrap_err();
            assert_eq!(err.code, "WORKSPACE_FORM_AMBIGUOUS");
            assert_eq!(err.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn form_scope_replay_rejects_a_changed_form_identity() {
        require_same_form(&None, &None).unwrap();
        require_same_form(
            &Some("form-a".to_owned()),
            &Some("form-a".to_owned()),
        )
        .unwrap();
        let err = require_same_form(
            &Some("form-a".to_owned()),
            &Some("form-b".to_owned()),
        )
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_AMBIGUOUS");
        assert_eq!(err.kind, FailureKind::Conflict);
        let err = require_same_form(&None, &Some("form-a".to_owned())).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_AMBIGUOUS");
    }

    #[test]
    fn submit_revision_guard_rejects_publish_between_reloads() {
        fn reloaded(
            document: WorkspaceDocument,
            menu: MenuDefinition,
        ) -> ReloadedForm {
            ReloadedForm {
                document,
                menu,
                authority: authority(&["staff"], false, false, true),
                approved_extension_fields: BTreeSet::new(),
            }
        }
        let first = reloaded(document(), menu());
        require_same_revision(&first, &reloaded(document(), menu())).unwrap();
        let mut published_document = document();
        published_document.version = 2;
        let err = require_same_revision(
            &first,
            &reloaded(published_document, menu()),
        )
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_DOCUMENT_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        let mut published_menu = menu();
        published_menu.version = 2;
        let err = require_same_revision(&first, &reloaded(document(), published_menu))
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        let mut retitled_menu = menu();
        retitled_menu.title = "Other record".to_owned();
        let err = require_same_revision(&first, &reloaded(document(), retitled_menu))
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        let changed_document = form_document(&[("form-a", &["shift_note"])]);
        let err = require_same_revision(&first, &reloaded(changed_document, menu()))
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_DOCUMENT_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
    }

    #[test]
    fn request_validation_bounds_an_explicit_form_id() {
        let mut valid = request();
        valid.form_id = Some("form-a".to_owned());
        require_request_valid(&valid).unwrap();
        let mut blank = request();
        blank.form_id = Some("  ".to_owned());
        let err = require_request_valid(&blank).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
        let mut oversize = request();
        oversize.form_id = Some("f".repeat(181));
        let err = require_request_valid(&oversize).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
    }

    #[test]
    fn relation_unavailable_fails_closed_as_unavailable() {
        let err = relation_unavailable();
        assert_eq!(err.code, "WORKSPACE_FORM_RELATION_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Unavailable);
    }

    #[test]
    fn form_scope_rejects_field_removed_from_newer_document_even_on_replay() {
        let mut registered = menu();
        registered.fields = vec![field("shift.note"), field("shift.hours")];
        let mut legacy = document();
        legacy.pages = vec![crate::workspace::workspace_document::PageDocument {
            id: "page-main".to_owned(),
            title: "Main".to_owned(),
            route: "ext/shift-record".to_owned(),
            children: vec![DocumentNode {
                id: "section-main".to_owned(),
                component: "section".to_owned(),
                field: None,
                label: None,
                text: None,
                props: BTreeMap::new(),
                children: vec![DocumentNode {
                    id: "node-shift_note".to_owned(),
                    component: "menu_field_value".to_owned(),
                    field: Some("shift_note".to_owned()),
                    label: None,
                    text: None,
                    props: BTreeMap::new(),
                    children: Vec::new(),
                }],
            }],
        }];
        require_fields(&registered, &json!({"shift_hours": 1})).unwrap();
        let err = require_form_scope(
            &request(),
            &legacy,
            &registered,
            Some(&json!({"shift_hours": 1})),
        )
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        assert_eq!(
            require_form_scope(
                &request(),
                &legacy,
                &registered,
                Some(&json!({"shift_note": "x"})),
            )
            .unwrap(),
            None
        );
        let own = ReplayScope {
            company_id: "company".to_owned(),
            actor_id: "editor-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("department-1".to_owned()),
            collection: "ext_shift_records".to_owned(),
            version: 1,
            values: json!({}),
        };
        require_replay_scope(Some(&own), &request(), "ext_shift_records", 1).unwrap();
        let err = require_form_scope(
            &request(),
            &legacy,
            &registered,
            Some(&json!({"shift_hours": 1})),
        )
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
    }

    #[test]
    fn submit_replay_rejects_wrong_actor_placement_and_collection() {
        let own = ReplayScope {
            company_id: "company".to_owned(),
            actor_id: "editor-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("department-1".to_owned()),
            collection: "ext_shift_records".to_owned(),
            version: 1,
            values: json!({}),
        };
        require_replay_scope(None, &request(), "ext_shift_records", 1).unwrap();
        require_replay_scope(Some(&own), &request(), "ext_shift_records", 1).unwrap();
        let mut foreign = own.clone();
        foreign.actor_id = "colleague-1".to_owned();
        let err = require_replay_scope(Some(&foreign), &request(), "ext_shift_records", 1)
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
        assert_eq!(err.kind, FailureKind::Conflict);
        assert_eq!(err.message, "This submission was already recorded with different content.");
        let mut moved = own.clone();
        moved.department_id = Some("department-2".to_owned());
        let err =
            require_replay_scope(Some(&moved), &request(), "ext_shift_records", 1).unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
        let err =
            require_replay_scope(Some(&own), &request(), "ext_other_records", 1).unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
        let mut unplaced = request();
        unplaced.branch_id = None;
        unplaced.department_id = None;
        let err =
            require_replay_scope(Some(&own), &unplaced, "ext_shift_records", 1).unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
    }

    #[test]
    fn submit_replay_rejects_key_reused_across_menu_revisions() {
        let mut stored = ReplayScope {
            company_id: "company".to_owned(),
            actor_id: "editor-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("department-1".to_owned()),
            collection: "ext_shift_records".to_owned(),
            version: 1,
            values: json!({"shift_note": "hello"}),
        };
        require_replay_scope(Some(&stored), &request(), "ext_shift_records", 1).unwrap();
        require_replay_scope(None, &request(), "ext_shift_records", 1).unwrap();
        for version in [2, 0] {
            stored.version = version;
            let err = require_replay_scope(Some(&stored), &request(), "ext_shift_records", 1)
                .unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
            assert_eq!(err.kind, FailureKind::Conflict);
            assert_eq!(
                err.message,
                "This submission was already recorded with different content."
            );
        }
        let mut foreign = stored.clone();
        foreign.actor_id = "colleague-1".to_owned();
        let err = require_replay_scope(Some(&foreign), &request(), "ext_shift_records", 1)
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
    }

    #[test]
    fn submit_replay_rejects_conflicting_payload_and_tenant() {
        let stored = ReplayScope {
            company_id: "company".to_owned(),
            actor_id: "editor-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("department-1".to_owned()),
            collection: "ext_shift_records".to_owned(),
            version: 1,
            values: json!({"shift_note": "hello", "shift_hours": 2}),
        };
        let fields = [field("shift.note"), field("shift.hours")];
        require_replay_payload(
            &stored.values,
            &json!({"shift_note": "hello", "shift_hours": 2}),
            &fields,
            &fields,
        )
        .unwrap();
        for submission in [
            json!({"shift_note": "hello"}),
            json!({"shift_note": null, "shift_hours": 2}),
            json!({}),
            json!({"shift_note": "other", "shift_hours": 2}),
            json!({"shift_hours": 3}),
            json!({"shift_note": "hello", "shift_hours": 3}),
        ] {
            let err =
                require_replay_payload(&stored.values, &submission, &fields, &fields).unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
            assert_eq!(err.kind, FailureKind::Conflict);
        }
        let err = require_replay_payload(
            &json!({"shift_note": "hello"}),
            &json!(["shift_note"]),
            &[field("shift.note")],
            &[field("shift.note")],
        )
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
        let mut foreign_tenant = request();
        foreign_tenant.company_id = "other-company".to_owned();
        let err = require_replay_scope(Some(&stored), &foreign_tenant, "ext_shift_records", 1)
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
        assert_eq!(err.kind, FailureKind::Conflict);
        assert_eq!(err.message, "This submission was already recorded with different content.");
    }

    #[test]
    fn submit_replay_allows_defaulted_retry_and_rejects_changed_body() {
        let mut hours = field("shift.hours");
        hours.default = Some(json!(2));
        let permitted = [field("shift.note"), hours];
        let stored = json!({"shift_note": "hello", "shift_hours": 2});
        require_replay_payload(&stored, &json!({"shift_note": "hello"}), &permitted, &permitted)
            .unwrap();
        require_replay_payload(
            &stored,
            &json!({"shift_note": "hello", "shift_hours": 2}),
            &permitted,
            &permitted,
        )
        .unwrap();
        let err = require_replay_payload(
            &stored,
            &json!({"shift_note": "hello", "shift_hours": null}),
            &permitted,
            &permitted,
        )
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
        assert_eq!(err.kind, FailureKind::Conflict);
        for submission in [
            json!({}),
            json!({"shift_note": null}),
            json!({"shift_hours": 2}),
            json!({"shift_note": "hello", "shift_hours": 3}),
            json!({"shift_note": "other"}),
        ] {
            let err =
                require_replay_payload(&stored, &submission, &permitted, &permitted).unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
            assert_eq!(err.kind, FailureKind::Conflict);
            assert_eq!(
                err.message,
                "This submission was already recorded with different content."
            );
        }
        let granted = json!({"shift_note": "hi", "shift_salary": "9"});
        require_replay_payload(
            &granted,
            &json!({"shift_note": "hi"}),
            &[field("shift.note")],
            &[field("shift.note"), field("shift.salary")],
        )
        .unwrap();
        let both = [field("shift.note"), field("shift.salary")];
        let err = require_replay_payload(
            &granted,
            &json!({"shift_note": "hi", "shift_salary": "10"}),
            &both,
            &both,
        )
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
    }

    #[test]
    fn submit_replay_uses_menu_default_for_write_only_field() {
        let mut menu_hours = field("shift.hours");
        menu_hours.default = Some(json!(2));
        let menu_fields = [field("shift.note"), menu_hours];
        let permitted = [field("shift.note"), field("shift.hours")];
        let stored = json!({"shift_note": "hello", "shift_hours": 2});
        require_replay_payload(
            &stored,
            &json!({"shift_note": "hello"}),
            &permitted,
            &menu_fields,
        )
        .unwrap();
        let err = require_replay_payload(
            &stored,
            &json!({"shift_note": "hello", "shift_hours": null}),
            &permitted,
            &menu_fields,
        )
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
        assert_eq!(err.kind, FailureKind::Conflict);
        require_replay_payload(
            &stored,
            &json!({"shift_note": "hello", "shift_hours": 2}),
            &permitted,
            &menu_fields,
        )
        .unwrap();
        let err = require_replay_payload(
            &stored,
            &json!({"shift_note": "hello", "shift_hours": 3}),
            &permitted,
            &menu_fields,
        )
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
        assert_eq!(err.kind, FailureKind::Conflict);
    }

    #[test]
    fn submit_replay_matches_explicit_null_against_cleared_stored_record() {
        let mut hours = field("shift.hours");
        hours.default = Some(json!(8));
        let permitted = [field("shift.note"), hours];
        let stored = json!({"shift_note": "hello"});
        require_replay_payload(
            &stored,
            &json!({"shift_note": "hello", "shift_hours": null}),
            &permitted,
            &permitted,
        )
        .unwrap();
        require_replay_payload(
            &json!({}),
            &json!({"shift_hours": null}),
            &permitted,
            &permitted,
        )
        .unwrap();
        for submission in [
            json!({"shift_note": "hello"}),
            json!({"shift_note": "hello", "shift_hours": 8}),
        ] {
            let err =
                require_replay_payload(&stored, &submission, &permitted, &permitted).unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
            assert_eq!(err.kind, FailureKind::Conflict);
        }
        let mut menu_hours = field("shift.hours");
        menu_hours.default = Some(json!(8));
        let menu_fields = [field("shift.note"), menu_hours];
        let write_only = [field("shift.note"), field("shift.hours")];
        require_replay_payload(
            &stored,
            &json!({"shift_note": "hello", "shift_hours": null}),
            &write_only,
            &menu_fields,
        )
        .unwrap();
        let err = require_replay_payload(
            &stored,
            &json!({"shift_note": "hello"}),
            &write_only,
            &menu_fields,
        )
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
        assert_eq!(err.kind, FailureKind::Conflict);
    }

    #[test]
    fn submit_replay_rejects_omitted_required_field_with_default() {
        let mut note = field("shift.note");
        note.required = true;
        note.default = Some(json!("hello"));
        let fields = [note];
        let stored = json!({"shift_note": "hello"});
        require_replay_payload(&stored, &json!({"shift_note": "hello"}), &fields, &fields).unwrap();
        for submission in [json!({}), json!({"shift_note": null})] {
            let err = require_replay_payload(&stored, &submission, &fields, &fields).unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
            assert_eq!(err.kind, FailureKind::Conflict);
        }
        let err = require_replay_payload(
            &stored,
            &json!({"shift_note": "other"}),
            &fields,
            &fields,
        )
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
        assert_eq!(err.kind, FailureKind::Conflict);
    }

    #[test]
    fn submit_replay_rejects_non_permitted_incoming_value() {
        let permitted = [field("shift.note")];
        let menu_fields = [field("shift.note"), field("shift.salary")];
        let stored = json!({"shift_note": "hi", "shift_salary": "9"});
        require_replay_payload(
            &stored,
            &json!({"shift_note": "hi"}),
            &permitted,
            &menu_fields,
        )
        .unwrap();
        require_replay_payload(
            &stored,
            &json!({"shift_note": "hi", "shift_salary": null}),
            &permitted,
            &menu_fields,
        )
        .unwrap();
        for submission in [
            json!({"shift_note": "hi", "shift_salary": "10"}),
            json!({"shift_note": "hi", "shift_salary": "9"}),
            json!({"shift_note": "hi", "shift_unknown": "x"}),
        ] {
            let err =
                require_replay_payload(&stored, &submission, &permitted, &menu_fields).unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
            assert_eq!(err.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn replay_receipt_returns_only_fields_permitted_after_grant_change() {
        let stored = replay_scope(json!({
            "shift_note": "hi",
            "shift_salary": "9",
            "shift_amount": 500,
            "shift_hours": 3,
        }));
        let mut amount = field("shift.amount");
        amount.kind = MenuFieldKind::Money;
        let mut hours = field("shift.hours");
        hours.kind = MenuFieldKind::Number;
        let receipt =
            replay_receipt(&stored, &reloaded_form(), &[field("shift.note")]).unwrap();
        assert_eq!(receipt.menu_id, "menu-shift-record");
        assert_eq!(receipt.company_id, "company");
        assert_eq!(receipt.version, 1);
        assert_eq!(receipt.collection, "ext_shift_records");
        assert_eq!(
            receipt.values,
            BTreeMap::from([(
                "shift_note".to_owned(),
                MenuSubmissionValue::Text("hi".to_owned()),
            )])
        );
        assert_eq!(
            receipt.extension_values,
            BTreeMap::from([(
                "shift.note".to_owned(),
                MenuSubmissionValue::Text("hi".to_owned()),
            )])
        );
        let receipt = replay_receipt(
            &stored,
            &reloaded_form(),
            &[field("shift.note"), amount, hours],
        )
        .unwrap();
        assert_eq!(
            receipt.values.get("shift_amount"),
            Some(&MenuSubmissionValue::Money(500))
        );
        assert_eq!(
            receipt.values.get("shift_hours"),
            Some(&MenuSubmissionValue::Number(3))
        );
        assert_eq!(
            receipt.extension_values.get("shift.amount"),
            Some(&MenuSubmissionValue::Money(500))
        );
        assert!(!receipt.values.contains_key("shift_salary"));
        assert!(!receipt.extension_values.contains_key("shift.salary"));
    }

    #[test]
    fn replay_receipt_skips_missing_and_null_stored_fields() {
        let stored = replay_scope(json!({"shift_note": null}));
        let receipt = replay_receipt(
            &stored,
            &reloaded_form(),
            &[field("shift.note"), field("shift.hours")],
        )
        .unwrap();
        assert!(receipt.values.is_empty());
        assert!(receipt.extension_values.is_empty());
    }

    #[test]
    fn replay_receipt_rejects_row_from_another_collection_or_version() {
        let mut other_collection = replay_scope(json!({"shift_note": "hi"}));
        other_collection.collection = "ext_other_records".to_owned();
        let err = replay_receipt(
            &other_collection,
            &reloaded_form(),
            &[field("shift.note")],
        )
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
        assert_eq!(err.kind, FailureKind::Conflict);
        let mut other_version = replay_scope(json!({"shift_note": "hi"}));
        other_version.version = 2;
        let err =
            replay_receipt(&other_version, &reloaded_form(), &[field("shift.note")])
                .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT");
        assert_eq!(err.kind, FailureKind::Conflict);
    }

    #[test]
    fn replay_receipt_rejects_corrupt_stored_values_and_ambiguous_grant() {
        let corrupt = replay_scope(json!({"shift_note": 42}));
        let err =
            replay_receipt(&corrupt, &reloaded_form(), &[field("shift.note")]).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_STORED_INVALID");
        assert_eq!(err.kind, FailureKind::Unavailable);
        let non_object = replay_scope(json!(["shift_note"]));
        let err =
            replay_receipt(&non_object, &reloaded_form(), &[field("shift.note")]).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_STORED_INVALID");
        let stored = replay_scope(json!({"shift_note": "hi"}));
        let err = replay_receipt(
            &stored,
            &reloaded_form(),
            &[field("shift.note"), field("shift.note")],
        )
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        let mut rebound = field("shift.hours");
        rebound.extension_field = "shift.note".to_owned();
        let err = replay_receipt(
            &stored,
            &reloaded_form(),
            &[field("shift.note"), rebound],
        )
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
    }

    const PG345_DDL: &str = r#"
CREATE TABLE public.workspace_document_revisions (
    company_id TEXT NOT NULL CHECK (char_length(company_id) BETWEEN 1 AND 180),
    workspace_id TEXT NOT NULL CHECK (char_length(workspace_id) BETWEEN 1 AND 180),
    menu_id TEXT NOT NULL CHECK (char_length(menu_id) BETWEEN 1 AND 180),
    version BIGINT NOT NULL CHECK (version > 0 AND version <= 9007199254740991),
    state TEXT NOT NULL CHECK (state IN ('draft', 'published', 'disabled')),
    content_hash TEXT NOT NULL CHECK (content_hash ~ '^[0-9a-f]{64}$'),
    document_json JSONB NOT NULL CHECK (COALESCE(
        jsonb_typeof(document_json) = 'object'
        AND document_json -> 'id' = to_jsonb(workspace_id)
        AND document_json -> 'companyId' = to_jsonb(company_id)
        AND document_json -> 'menuId' = to_jsonb(menu_id)
        AND document_json -> 'version' = to_jsonb(version)
        AND document_json -> 'state' = to_jsonb(state)
        AND jsonb_typeof(document_json -> 'title') = 'string'
        AND jsonb_typeof(document_json -> 'pages') = 'array'
        AND octet_length(document_json::text) <= 4194304,
        FALSE)),
    created_by TEXT NOT NULL CHECK (char_length(created_by) BETWEEN 1 AND 180),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    PRIMARY KEY (company_id, workspace_id, version)
);
CREATE INDEX workspace_document_revisions_menu
    ON public.workspace_document_revisions (company_id, menu_id, version);
CREATE INDEX workspace_document_revisions_company
    ON public.workspace_document_revisions (company_id, created_at);
CREATE TABLE public.workspace_document_active (
    company_id TEXT NOT NULL CHECK (char_length(company_id) BETWEEN 1 AND 180),
    workspace_id TEXT NOT NULL CHECK (char_length(workspace_id) BETWEEN 1 AND 180),
    menu_id TEXT NOT NULL CHECK (char_length(menu_id) BETWEEN 1 AND 180),
    version BIGINT NOT NULL CHECK (version > 0 AND version <= 9007199254740991),
    pointer_version BIGINT NOT NULL CHECK (pointer_version > 0 AND pointer_version <= 9007199254740991),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    updated_at BIGINT NOT NULL CHECK (updated_at > 0),
    PRIMARY KEY (company_id, workspace_id),
    FOREIGN KEY (company_id, workspace_id, version)
        REFERENCES public.workspace_document_revisions (company_id, workspace_id, version)
        ON DELETE RESTRICT ON UPDATE RESTRICT,
    CHECK (updated_at >= created_at)
);
CREATE TABLE public.workspace_document_activation_grants (
    grant_id TEXT NOT NULL CHECK (char_length(grant_id) BETWEEN 1 AND 180),
    company_id TEXT NOT NULL CHECK (char_length(company_id) BETWEEN 1 AND 180),
    workspace_id TEXT NOT NULL CHECK (char_length(workspace_id) BETWEEN 1 AND 180),
    menu_id TEXT NOT NULL CHECK (char_length(menu_id) BETWEEN 1 AND 180),
    candidate_version BIGINT NOT NULL CHECK (candidate_version > 0 AND candidate_version <= 9007199254740991),
    candidate_hash TEXT NOT NULL CHECK (candidate_hash ~ '^[0-9a-f]{64}$'),
    baseline_version BIGINT NOT NULL CHECK (baseline_version > 0 AND baseline_version <= 9007199254740991),
    baseline_hash TEXT NOT NULL CHECK (baseline_hash ~ '^[0-9a-f]{64}$'),
    menu_hash TEXT NOT NULL CHECK (menu_hash ~ '^[0-9a-f]{64}$'),
    actor_id TEXT NOT NULL CHECK (char_length(actor_id) BETWEEN 1 AND 180),
    expected_pointer_version BIGINT NOT NULL CHECK (expected_pointer_version >= 0 AND expected_pointer_version <= 9007199254740991),
    granted_at BIGINT NOT NULL CHECK (granted_at > 0),
    expires_at BIGINT NOT NULL CHECK (expires_at > granted_at),
    consumed_at BIGINT NULL,
    PRIMARY KEY (grant_id),
    CHECK (consumed_at IS NULL OR consumed_at >= granted_at)
);
CREATE INDEX workspace_document_activation_grants_scope
    ON public.workspace_document_activation_grants (company_id, workspace_id, candidate_version, expected_pointer_version)
    WHERE consumed_at IS NULL;
CREATE TABLE public.supplementary_menu_published(company_id text NOT NULL,menu_id text NOT NULL,version bigint NOT NULL,state text NOT NULL,definition_json jsonb NOT NULL,created_at bigint NOT NULL,updated_at bigint NOT NULL,PRIMARY KEY(company_id,menu_id));
CREATE TABLE public.supplementary_menu_pending_review(company_id text NOT NULL,menu_id text NOT NULL,draft_version bigint NOT NULL,definition_json jsonb NOT NULL,gate_json jsonb NOT NULL,actor_id text,decision text NOT NULL,created_at bigint NOT NULL,updated_at bigint NOT NULL,PRIMARY KEY(company_id,menu_id));
CREATE TABLE public.erpx_menu_form_submissions(id bigint GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,company_id text NOT NULL,menu_id text NOT NULL,menu_version bigint NOT NULL,idempotency_key text NOT NULL,actor_id text NOT NULL,branch_id text,department_id text,collection text NOT NULL,values_json jsonb NOT NULL,extension_values_json jsonb NOT NULL,preserved_json jsonb NOT NULL,created_at bigint NOT NULL,UNIQUE(company_id,menu_id,idempotency_key));
CREATE TABLE public.iam_members(company_id text NOT NULL,user_id text NOT NULL,status text NOT NULL,PRIMARY KEY(company_id,user_id));
CREATE TABLE public.assignments(id bigint PRIMARY KEY,company_id text NOT NULL,user_id text NOT NULL,role text NOT NULL,scope_kind text NOT NULL,scope_node_id text NOT NULL);
CREATE TABLE public.organization_nodes(id text NOT NULL,company_id text NOT NULL,kind text NOT NULL,status text NOT NULL,branch_id text);
CREATE FUNCTION public.iam_assignment_active(bigint,bigint) RETURNS boolean LANGUAGE sql IMMUTABLE AS $$ SELECT true $$;
CREATE FUNCTION public.iam_principal_active(text,text,bigint) RETURNS boolean LANGUAGE sql IMMUTABLE AS $$ SELECT true $$;
CREATE TABLE public.iam_permissions(id text PRIMARY KEY,definition jsonb NOT NULL);
CREATE TABLE public.iam_roles(company_id text NOT NULL,id text NOT NULL,name text NOT NULL,built_in boolean NOT NULL DEFAULT false,published_revision integer NOT NULL DEFAULT 0,status text NOT NULL DEFAULT 'active' CHECK(status IN ('active','archived')),PRIMARY KEY(company_id,id));
CREATE TABLE public.iam_role_revisions(company_id text NOT NULL,role_id text NOT NULL,revision integer NOT NULL CHECK(revision>0),permissions_json jsonb NOT NULL,grantable_json jsonb NOT NULL DEFAULT '[]',scopes_json jsonb NOT NULL,created_by text NOT NULL,created_at bigint NOT NULL,PRIMARY KEY(company_id,role_id,revision),FOREIGN KEY(company_id,role_id) REFERENCES public.iam_roles(company_id,id));
INSERT INTO public.iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','staff','staff',false,1,'active');
INSERT INTO public.iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','staff',1,'[]','[]','["holding"]','system',0);
CREATE FUNCTION public.iam_role_allows(role_key text,company_key text,permission_key text) RETURNS boolean LANGUAGE sql STABLE AS $$ SELECT EXISTS(SELECT 1 FROM public.iam_roles r JOIN public.iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision JOIN public.iam_permissions p ON p.id=permission_key AND p.definition->>'availability'='live' WHERE r.id=role_key AND r.company_id IN ('*',company_key) AND r.status='active' AND v.permissions_json @> jsonb_build_array(permission_key)) $$;
CREATE FUNCTION workspace_document_revision_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'WORKSPACE_DOCUMENT_REVISION_IMMUTABLE' USING ERRCODE = '23514';
END $$;
CREATE TRIGGER workspace_document_revision_immutable BEFORE UPDATE OR DELETE ON workspace_document_revisions
    FOR EACH ROW EXECUTE FUNCTION workspace_document_revision_immutable();
CREATE FUNCTION public.workspace_document_strip_presentation(p_value JSONB, p_in_props BOOLEAN) RETURNS JSONB LANGUAGE plpgsql IMMUTABLE SET search_path = pg_catalog, pg_temp AS $$
DECLARE
    prop_key TEXT;
    prop_value JSONB;
    item JSONB;
    result JSONB;
    parts JSONB;
BEGIN
    IF p_value IS NULL THEN
        RETURN NULL;
    END IF;
    IF jsonb_typeof(p_value) = 'object' THEN
        result := '{}'::JSONB;
        FOR prop_key, prop_value IN SELECT * FROM jsonb_each(p_value) LOOP
            IF p_in_props THEN
                IF prop_key <> 'label' THEN
                    result := result || jsonb_build_object(prop_key, public.workspace_document_strip_presentation(prop_value, TRUE));
                END IF;
            ELSIF prop_key IN ('title', 'label', 'text') THEN
                NULL;
            ELSIF prop_key = 'props' THEN
                result := result || jsonb_build_object(prop_key, public.workspace_document_strip_presentation(prop_value, TRUE));
            ELSE
                result := result || jsonb_build_object(prop_key, public.workspace_document_strip_presentation(prop_value, FALSE));
            END IF;
        END LOOP;
        RETURN result;
    ELSIF jsonb_typeof(p_value) = 'array' THEN
        parts := '[]'::JSONB;
        FOR item IN SELECT * FROM jsonb_array_elements(p_value) LOOP
            parts := parts || jsonb_build_array(public.workspace_document_strip_presentation(item, p_in_props));
        END LOOP;
        RETURN parts;
    ELSE
        RETURN p_value;
    END IF;
END $$;
CREATE FUNCTION workspace_document_grant_guard() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
    revision_hash TEXT;
    revision_creator TEXT;
    revision_state TEXT;
    baseline_hash_db TEXT;
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_DELETE_FORBIDDEN' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'INSERT' THEN
        SELECT content_hash, created_by, state INTO revision_hash, revision_creator, revision_state
            FROM public.workspace_document_revisions
            WHERE company_id = NEW.company_id AND workspace_id = NEW.workspace_id
              AND version = NEW.candidate_version AND menu_id = NEW.menu_id;
        IF revision_hash IS NULL OR revision_hash IS DISTINCT FROM NEW.candidate_hash THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH' USING ERRCODE = '23514';
        END IF;
        IF revision_state IS DISTINCT FROM 'published' THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_NOT_PUBLISHED' USING ERRCODE = '23514';
        END IF;
        SELECT content_hash INTO baseline_hash_db
            FROM public.workspace_document_revisions
            WHERE company_id = NEW.company_id AND workspace_id = NEW.workspace_id
              AND version = NEW.baseline_version;
        IF baseline_hash_db IS NULL OR baseline_hash_db IS DISTINCT FROM NEW.baseline_hash THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH' USING ERRCODE = '23514';
        END IF;
        IF revision_creator = NEW.actor_id THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_SAME_ACTOR' USING ERRCODE = '23514';
        END IF;
        IF NOT EXISTS (
            SELECT 1 FROM public.iam_members m
            WHERE m.company_id = NEW.company_id AND m.user_id = NEW.actor_id AND m.status = 'active'
        ) OR NOT EXISTS (
            SELECT 1 FROM public.assignments a
            WHERE a.company_id = NEW.company_id AND a.user_id = NEW.actor_id
              AND public.iam_assignment_active(a.id, NEW.granted_at)
              AND public.iam_principal_active(NEW.actor_id, NEW.company_id, NEW.granted_at)
        ) THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_PRINCIPAL_INACTIVE' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF OLD.consumed_at IS NOT NULL
        OR NEW.consumed_at IS NULL
        OR NEW.grant_id IS DISTINCT FROM OLD.grant_id
        OR NEW.company_id IS DISTINCT FROM OLD.company_id
        OR NEW.workspace_id IS DISTINCT FROM OLD.workspace_id
        OR NEW.menu_id IS DISTINCT FROM OLD.menu_id
        OR NEW.candidate_version IS DISTINCT FROM OLD.candidate_version
        OR NEW.candidate_hash IS DISTINCT FROM OLD.candidate_hash
        OR NEW.baseline_version IS DISTINCT FROM OLD.baseline_version
        OR NEW.baseline_hash IS DISTINCT FROM OLD.baseline_hash
        OR NEW.menu_hash IS DISTINCT FROM OLD.menu_hash
        OR NEW.actor_id IS DISTINCT FROM OLD.actor_id
        OR NEW.expected_pointer_version IS DISTINCT FROM OLD.expected_pointer_version
        OR NEW.granted_at IS DISTINCT FROM OLD.granted_at
        OR NEW.expires_at IS DISTINCT FROM OLD.expires_at THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_UPDATE_INVALID' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workspace_document_grant_guard BEFORE INSERT OR UPDATE OR DELETE ON workspace_document_activation_grants
    FOR EACH ROW EXECUTE FUNCTION workspace_document_grant_guard();
CREATE FUNCTION workspace_document_active_guard() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
    revision_menu TEXT;
    revision_state TEXT;
    revision_hash TEXT;
    expected_pointer BIGINT;
    grant_key TEXT;
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_DELETE_FORBIDDEN' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'INSERT' THEN
        IF NEW.pointer_version <> 1 THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_CAS_INVALID' USING ERRCODE = '23514';
        END IF;
        expected_pointer := 0;
    ELSE
        IF NEW.company_id IS DISTINCT FROM OLD.company_id
            OR NEW.workspace_id IS DISTINCT FROM OLD.workspace_id
            OR NEW.created_at IS DISTINCT FROM OLD.created_at
            OR NEW.pointer_version <> OLD.pointer_version + 1
            OR NEW.updated_at < OLD.updated_at THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_CAS_INVALID' USING ERRCODE = '23514';
        END IF;
        expected_pointer := OLD.pointer_version;
    END IF;
    SELECT menu_id, state, content_hash INTO revision_menu, revision_state, revision_hash
        FROM public.workspace_document_revisions
        WHERE company_id = NEW.company_id AND workspace_id = NEW.workspace_id AND version = NEW.version;
    IF revision_menu IS NULL OR revision_menu IS DISTINCT FROM NEW.menu_id THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_MENU_MISMATCH' USING ERRCODE = '23514';
    END IF;
    IF revision_state IS DISTINCT FROM 'published' THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_NOT_PUBLISHED' USING ERRCODE = '23514';
    END IF;
    SELECT grant_id INTO grant_key FROM public.workspace_document_activation_grants
        WHERE company_id = NEW.company_id AND workspace_id = NEW.workspace_id
          AND menu_id = NEW.menu_id AND candidate_version = NEW.version
          AND candidate_hash = revision_hash
          AND expected_pointer_version = expected_pointer
          AND consumed_at IS NULL
          AND granted_at <= NEW.updated_at AND NEW.updated_at <= expires_at
        ORDER BY granted_at, grant_id
        LIMIT 1
        FOR UPDATE;
    IF grant_key IS NULL THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_GRANT_REQUIRED' USING ERRCODE = '23514';
    END IF;
    UPDATE public.workspace_document_activation_grants SET consumed_at = NEW.updated_at WHERE grant_id = grant_key;
    RETURN NEW;
END $$;
CREATE TRIGGER workspace_document_active_guard BEFORE INSERT OR UPDATE OR DELETE ON workspace_document_active
    FOR EACH ROW EXECUTE FUNCTION workspace_document_active_guard();
CREATE FUNCTION public.workspace_document_create_activation_grant(
    p_grant_id TEXT,
    p_company_id TEXT,
    p_workspace_id TEXT,
    p_menu_id TEXT,
    p_candidate_version BIGINT,
    p_candidate_hash TEXT,
    p_baseline_version BIGINT,
    p_baseline_hash TEXT,
    p_menu_hash TEXT,
    p_actor_id TEXT,
    p_expected_pointer_version BIGINT,
    p_granted_at BIGINT,
    p_expires_at BIGINT,
    p_requires_organization BOOLEAN,
    p_required_roles TEXT[]
) RETURNS TEXT LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
    candidate_menu TEXT;
    candidate_state TEXT;
    candidate_hash_db TEXT;
    candidate_creator TEXT;
    candidate_doc JSONB;
    baseline_menu TEXT;
    baseline_hash_db TEXT;
    baseline_doc JSONB;
    active_version BIGINT;
    derived_organization BOOLEAN := FALSE;
    published_doc JSONB;
    draft_doc JSONB;
    field_name TEXT;
    pub_field JSONB;
    draft_field JSONB;
    pub_write TEXT[];
    pub_read TEXT[];
    pub_export TEXT[];
    draft_write TEXT[];
    draft_read TEXT[];
    draft_export TEXT[];
    derived_tags TEXT[] := '{}'::TEXT[];
    tmp_tags TEXT[];
    menu_tag TEXT;
    required_role TEXT;
BEGIN
    SELECT menu_id, state, content_hash, created_by, document_json
        INTO candidate_menu, candidate_state, candidate_hash_db, candidate_creator, candidate_doc
        FROM public.workspace_document_revisions
        WHERE company_id = p_company_id AND workspace_id = p_workspace_id AND version = p_candidate_version;
    IF NOT FOUND OR candidate_menu IS DISTINCT FROM p_menu_id
        OR candidate_hash_db IS DISTINCT FROM p_candidate_hash
        OR candidate_state IS DISTINCT FROM 'published' THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH' USING ERRCODE = '23514';
    END IF;
    SELECT menu_id, content_hash, document_json
        INTO baseline_menu, baseline_hash_db, baseline_doc
        FROM public.workspace_document_revisions
        WHERE company_id = p_company_id AND workspace_id = p_workspace_id AND version = p_baseline_version;
    IF NOT FOUND OR baseline_hash_db IS DISTINCT FROM p_baseline_hash THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH' USING ERRCODE = '23514';
    END IF;
    SELECT version INTO active_version
        FROM public.workspace_document_active
        WHERE company_id = p_company_id AND workspace_id = p_workspace_id;
    IF FOUND THEN
        IF active_version <> p_baseline_version THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_BASELINE_MISMATCH' USING ERRCODE = '23514';
        END IF;
    ELSIF p_baseline_version <> p_candidate_version OR p_baseline_hash IS DISTINCT FROM p_candidate_hash THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_BASELINE_MISMATCH' USING ERRCODE = '23514';
    END IF;
    IF p_actor_id = candidate_creator THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_SAME_ACTOR' USING ERRCODE = '23514';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM public.iam_members m
        WHERE m.company_id = p_company_id AND m.user_id = p_actor_id AND m.status = 'active'
    ) OR NOT EXISTS (
        SELECT 1 FROM public.assignments a
        WHERE a.company_id = p_company_id AND a.user_id = p_actor_id
          AND public.iam_assignment_active(a.id, p_granted_at)
          AND public.iam_principal_active(p_actor_id, p_company_id, p_granted_at)
    ) THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_PRINCIPAL_INACTIVE' USING ERRCODE = '23514';
    END IF;
    IF baseline_menu IS DISTINCT FROM candidate_menu THEN
        derived_organization := TRUE;
    END IF;
    IF public.workspace_document_strip_presentation(candidate_doc - 'version', FALSE)
        IS DISTINCT FROM public.workspace_document_strip_presentation(baseline_doc - 'version', FALSE) THEN
        derived_organization := TRUE;
    END IF;
    IF p_candidate_version <= p_baseline_version
        AND (candidate_doc - 'version') IS DISTINCT FROM (baseline_doc - 'version') THEN
        derived_organization := TRUE;
    END IF;
    IF baseline_menu = candidate_menu THEN
        SELECT definition_json INTO published_doc
            FROM public.supplementary_menu_published
            WHERE company_id = p_company_id AND menu_id = p_menu_id;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_MENU_NOT_FOUND' USING ERRCODE = '23514';
        END IF;
        SELECT definition_json INTO draft_doc
            FROM public.supplementary_menu_pending_review
            WHERE company_id = p_company_id AND menu_id = p_menu_id;
        IF NOT FOUND THEN
            draft_doc := published_doc;
        END IF;
        FOR field_name IN
            SELECT DISTINCT name FROM (
                SELECT f->>'name' AS name FROM jsonb_array_elements(COALESCE(published_doc->'fields', '[]'::JSONB)) f
                UNION ALL
                SELECT f->>'name' AS name FROM jsonb_array_elements(COALESCE(draft_doc->'fields', '[]'::JSONB)) f
            ) all_names
        LOOP
            pub_field := NULL;
            SELECT f INTO pub_field FROM jsonb_array_elements(COALESCE(published_doc->'fields', '[]'::JSONB)) f
                WHERE f->>'name' = field_name LIMIT 1;
            draft_field := NULL;
            SELECT f INTO draft_field FROM jsonb_array_elements(COALESCE(draft_doc->'fields', '[]'::JSONB)) f
                WHERE f->>'name' = field_name LIMIT 1;
            pub_write := CASE WHEN pub_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(pub_field->'audience'), 0) = 0 THEN ARRAY['*']::TEXT[]
                ELSE ARRAY(SELECT jsonb_array_elements_text(pub_field->'audience')) END;
            pub_read := CASE WHEN pub_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(pub_field->'readAudience'), 0) = 0 THEN pub_write
                ELSE ARRAY(SELECT jsonb_array_elements_text(pub_field->'readAudience')) END;
            pub_export := CASE WHEN pub_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(pub_field->'exportAudience'), 0) = 0 THEN pub_read
                ELSE ARRAY(SELECT jsonb_array_elements_text(pub_field->'exportAudience')) END;
            draft_write := CASE WHEN draft_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(draft_field->'audience'), 0) = 0 THEN ARRAY['*']::TEXT[]
                ELSE ARRAY(SELECT jsonb_array_elements_text(draft_field->'audience')) END;
            draft_read := CASE WHEN draft_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(draft_field->'readAudience'), 0) = 0 THEN draft_write
                ELSE ARRAY(SELECT jsonb_array_elements_text(draft_field->'readAudience')) END;
            draft_export := CASE WHEN draft_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(draft_field->'exportAudience'), 0) = 0 THEN draft_read
                ELSE ARRAY(SELECT jsonb_array_elements_text(draft_field->'exportAudience')) END;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(draft_write) AS tag EXCEPT SELECT unnest(pub_write)) gained;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(pub_write) AS tag EXCEPT SELECT unnest(draft_write)) lost;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(draft_read) AS tag EXCEPT SELECT unnest(pub_read)) gained;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(pub_read) AS tag EXCEPT SELECT unnest(draft_read)) lost;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(draft_export) AS tag EXCEPT SELECT unnest(pub_export)) gained;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(pub_export) AS tag EXCEPT SELECT unnest(draft_export)) lost;
            derived_tags := derived_tags || tmp_tags;
        END LOOP;
        IF cardinality(derived_tags) > 0 THEN
        FOREACH menu_tag IN ARRAY derived_tags LOOP
            IF menu_tag = '*' THEN
                derived_organization := TRUE;
            ELSIF NOT EXISTS (
                SELECT 1 FROM public.assignments a
                WHERE a.company_id = p_company_id AND a.user_id = p_actor_id
                  AND public.iam_assignment_active(a.id, p_granted_at)
                  AND public.iam_principal_active(p_actor_id, p_company_id, p_granted_at)
                  AND public.iam_role_allows(a.role, p_company_id, menu_tag)
            ) THEN
                RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_ROLE_REQUIRED' USING ERRCODE = '23514';
            END IF;
        END LOOP;
        END IF;
    END IF;
    IF (COALESCE(p_requires_organization, FALSE) OR derived_organization) AND NOT EXISTS (
        SELECT 1 FROM public.assignments a
        WHERE a.company_id = p_company_id AND a.user_id = p_actor_id
          AND public.iam_assignment_active(a.id, p_granted_at)
          AND public.iam_principal_active(p_actor_id, p_company_id, p_granted_at)
          AND public.iam_role_allows(a.role, p_company_id, 'organization.manage')
    ) THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_ORGANIZATION_REQUIRED' USING ERRCODE = '23514';
    END IF;
    IF p_required_roles IS NOT NULL AND cardinality(p_required_roles) > 0 THEN
        FOREACH required_role IN ARRAY p_required_roles LOOP
            IF NOT EXISTS (
                SELECT 1 FROM public.assignments a
                WHERE a.company_id = p_company_id AND a.user_id = p_actor_id
                  AND public.iam_assignment_active(a.id, p_granted_at)
                  AND public.iam_principal_active(p_actor_id, p_company_id, p_granted_at)
                  AND public.iam_role_allows(a.role, p_company_id, required_role)
            ) THEN
                RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_ROLE_REQUIRED' USING ERRCODE = '23514';
            END IF;
        END LOOP;
    END IF;
    INSERT INTO public.workspace_document_activation_grants(
        grant_id, company_id, workspace_id, menu_id, candidate_version, candidate_hash,
        baseline_version, baseline_hash, menu_hash, actor_id, expected_pointer_version,
        granted_at, expires_at)
    VALUES (
        p_grant_id, p_company_id, p_workspace_id, p_menu_id, p_candidate_version, p_candidate_hash,
        p_baseline_version, p_baseline_hash, p_menu_hash, p_actor_id, p_expected_pointer_version,
        p_granted_at, p_expires_at);
    RETURN p_grant_id;
END $$;
REVOKE ALL ON FUNCTION public.workspace_document_create_activation_grant(TEXT, TEXT, TEXT, TEXT, BIGINT, TEXT, BIGINT, TEXT, TEXT, TEXT, BIGINT, BIGINT, BIGINT, BOOLEAN, TEXT[]) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.workspace_document_strip_presentation(JSONB, BOOLEAN) FROM PUBLIC;
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); BEGIN
    IF right(current_user, 10) = '_migration' AND EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = app_role) THEN
        EXECUTE format('GRANT SELECT, INSERT ON public.workspace_document_revisions TO %I', app_role);
        EXECUTE format('GRANT SELECT, INSERT, UPDATE ON public.workspace_document_active TO %I', app_role);
        EXECUTE format('GRANT SELECT ON public.workspace_document_activation_grants TO %I', app_role);
        EXECUTE format('GRANT EXECUTE ON FUNCTION public.workspace_document_create_activation_grant(TEXT, TEXT, TEXT, TEXT, BIGINT, TEXT, BIGINT, TEXT, TEXT, TEXT, BIGINT, BIGINT, BIGINT, BOOLEAN, TEXT[]) TO %I', app_role);
    END IF;
END; $$;
"#;

    fn pg345_admin_options() -> sqlx::postgres::PgConnectOptions {
        use std::str::FromStr as _;
        let url = std::env::var("ERPX_TEST_ADMIN_URL").expect("ERPX_TEST_ADMIN_URL required");
        let options =
            sqlx::postgres::PgConnectOptions::from_str(&url).expect("invalid ERPX_TEST_ADMIN_URL");
        assert!(
            matches!(options.get_host(), "127.0.0.1" | "localhost" | "::1"),
            "ERPX_TEST_ADMIN_URL host must be loopback"
        );
        options
    }

    async fn pg345_database(options: &sqlx::postgres::PgConnectOptions) -> (String, PgConnection) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        );
        let name = format!("erpx_dev_rust_pg345_{token}");
        let mut admin = PgConnection::connect_with(options)
            .await
            .expect("test administrator unavailable");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let mut conn = PgConnection::connect_with(&options.clone().database(&name))
            .await
            .unwrap();
        sqlx::raw_sql(PG345_DDL).execute(&mut conn).await.unwrap();
        (name, conn)
    }

    async fn pg345_drop(options: &sqlx::postgres::PgConnectOptions, name: &str) {
        let mut admin = PgConnection::connect_with(options)
            .await
            .expect("test administrator unavailable");
        for attempt in 0..30 {
            match sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut admin)
                .await
            {
                Ok(_) => return,
                Err(error) => {
                    if attempt == 29 {
                        panic!("drop pg345 database failed: {error}");
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
            }
        }
    }

    #[tokio::test]
    #[ignore = "requires ERPX_TEST_ADMIN_URL loopback disposable database"]
    async fn pg345_form_fields_submit_edit_rollback() {
        let options = pg345_admin_options();
        let (name, conn) = pg345_database(&options).await;
        let run = tokio::spawn(async move {
            let mut conn = conn;
            let mut menu = menu();
            menu.fields = vec![field("shift.note")];
            let doc = form_document(&[("form-main", &["shift_note"])]);
            let definition = serde_json::to_value(&menu).unwrap();
            sqlx::query("INSERT INTO public.supplementary_menu_published(company_id,menu_id,version,state,definition_json,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$6)")
                .bind("company")
                .bind("menu-shift-record")
                .bind(1_i64)
                .bind("published")
                .bind(&definition)
                .bind(1_700_000_000_000_i64)
                .execute(&mut conn)
                .await
                .unwrap();
            let document_json = serde_json::to_value(&doc).unwrap();
            sqlx::query("INSERT INTO public.workspace_document_revisions(company_id,workspace_id,menu_id,version,state,content_hash,document_json,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)")
                .bind("company")
                .bind("workspace-shift")
                .bind("menu-shift-record")
                .bind(1_i64)
                .bind("published")
                .bind(doc.content_hash())
                .bind(&document_json)
                .bind("editor-1")
                .bind(1_700_000_000_000_i64)
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::query("INSERT INTO public.iam_members(company_id,user_id,status) VALUES('company','editor-1','active')")
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::query("INSERT INTO public.assignments(id,company_id,user_id,role,scope_kind,scope_node_id) VALUES(1,'company','editor-1','staff','holding','holding-1')")
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::query("INSERT INTO public.iam_members(company_id,user_id,status) VALUES('company','approver-1','active')")
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::query("INSERT INTO public.assignments(id,company_id,user_id,role,scope_kind,scope_node_id) VALUES(2,'company','approver-1','staff','holding','holding-1')")
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::query("INSERT INTO public.workspace_document_activation_grants(grant_id,company_id,workspace_id,menu_id,candidate_version,candidate_hash,baseline_version,baseline_hash,menu_hash,actor_id,expected_pointer_version,granted_at,expires_at) VALUES('pg345-form-seed-grant','company','workspace-shift','menu-shift-record',1,$1,1,$1,$1,'approver-1',0,1700000000000,1700000300000)")
                .bind(doc.content_hash())
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::query("INSERT INTO public.workspace_document_active(company_id,workspace_id,menu_id,version,pointer_version,created_at,updated_at) VALUES('company','workspace-shift','menu-shift-record',1,1,$1,$1)")
                .bind(1_700_000_000_000_i64)
                .execute(&mut conn)
                .await
                .unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let fields = {
                let mut adapter = PgWorkspaceForm::new(&mut *tx).with_approved_fields(
                    "company",
                    BTreeSet::from(["shift.note".to_owned()]),
                );
                adapter.fields(&request()).await.unwrap()
            };
            assert!(fields.iter().any(|item| item.name == "shift_note"));
            tx.commit().await.unwrap();
            let submit = |key: &str, value: &str| WorkspaceFormSubmitRequest {
                form: request(),
                submission: json!({ "shift_note": value }),
                idempotency_key: key.to_owned(),
            };
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceForm::new(&mut *tx).with_approved_fields(
                    "company",
                    BTreeSet::from(["shift.note".to_owned()]),
                );
                let validated = adapter
                    .submit(&submit("pg345-submit-1", "night-shift"))
                    .await
                    .unwrap();
                assert_eq!(validated.collection, "ext_shift_records");
                assert_eq!(validated.values.len(), 1);
            }
            tx.commit().await.unwrap();
            let submission_id: i64 = sqlx::query_scalar(
                "SELECT id FROM public.erpx_menu_form_submissions WHERE company_id='company' AND idempotency_key='pg345-submit-1'",
            )
            .fetch_one(&mut conn)
            .await
            .unwrap();
            assert!(submission_id >= 1);
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceForm::new(&mut *tx).with_approved_fields(
                    "company",
                    BTreeSet::from(["shift.note".to_owned()]),
                );
                adapter
                    .submit(&submit("pg345-submit-1", "night-shift"))
                    .await
                    .unwrap();
            }
            tx.commit().await.unwrap();
            let replay_count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM public.erpx_menu_form_submissions WHERE company_id='company' AND idempotency_key='pg345-submit-1'",
            )
            .fetch_one(&mut conn)
            .await
            .unwrap();
            assert_eq!(replay_count, 1);
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceForm::new(&mut *tx).with_approved_fields(
                    "company",
                    BTreeSet::from(["shift.note".to_owned()]),
                );
                adapter
                    .edit(&WorkspaceFormEditRequest {
                        form: request(),
                        submission: json!({ "shift_note": "day-shift" }),
                        submission_id,
                    })
                    .await
                    .unwrap();
            }
            tx.commit().await.unwrap();
            let stored: Value =
                sqlx::query_scalar("SELECT values_json FROM public.erpx_menu_form_submissions WHERE id=$1")
                    .bind(submission_id)
                    .fetch_one(&mut conn)
                    .await
                    .unwrap();
            assert_eq!(stored["shift_note"], json!("day-shift"));
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceForm::new(&mut *tx).with_approved_fields(
                    "company",
                    BTreeSet::from(["shift.note".to_owned()]),
                );
                adapter
                    .submit(&submit("pg345-rollback-1", "discarded"))
                    .await
                    .unwrap();
            }
            tx.rollback().await.unwrap();
            let rolled_back: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM public.erpx_menu_form_submissions WHERE company_id='company' AND idempotency_key='pg345-rollback-1'",
            )
            .fetch_one(&mut conn)
            .await
            .unwrap();
            assert_eq!(rolled_back, 0);
            conn.close().await.unwrap();
        })
        .await;
        pg345_drop(&options, &name).await;
        if let Err(error) = run {
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            panic!("pg345 form scenario cancelled");
        }
    }
}
