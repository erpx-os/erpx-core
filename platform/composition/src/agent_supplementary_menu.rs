use erpx_agent_server::public::supplementary_menu::{
    ApprovedFields, FieldAccess, MENU_PUBLISHED_MAX_BATCHES, MENU_PUBLISHED_PAGE_SIZE,
    MENU_PUBLISHED_RAW_BATCH, MENU_SUBMISSION_READ_LIMIT, MenuDefinitionState, MenuFieldKind,
    MenuPublishGate, MenuPublishedSummary, PermissionImpact, PgSupplementaryMenu,
    ProjectedSchema, ProjectedWorkspaceDocument, PublishedWorkspace, SupplementaryMenuError,
    SupplementaryMenuPorts, ValidatedMenuSubmission, VisibleMenuSubmission,
    WorkspacePreviewInput, WorkspaceProjectionInput, encode_menu_cursor, parse_menu_definition,
    project_schema, project_workspace_view,
};
use erpx_agent_server::public::supplementary_menu::{MenuDefinition, validate_menu_definition};
use erpx_agent_server::public::supplementary_menu_http::{
    MenuPermissionImpactHttpInput, MenuPublishContext, MenuPublishedListPage, MenuReadContext,
    MenuSubmissionContext, SupplementaryMenuAssessmentsHttpRequest, SupplementaryMenuHttpBackend,
    SupplementaryMenuHttpFuture, SupplementaryMenuHttpTarget,
    SupplementaryMenuLifecycleHttpRequest, SupplementaryMenuPendingReviewHttpRequest,
    SupplementaryMenuPermissionImpactHttpRequest, SupplementaryMenuPublishHttpRequest,
    SupplementaryMenuPublishedHttpRequest, SupplementaryMenuPublishedListHttpRequest,
    SupplementaryMenuPublishedWorkspaceHttpRequest,
    SupplementaryMenuReviewDecisionHttpRequest, SupplementaryMenuSubmissionEditHttpRequest,
    SupplementaryMenuSubmissionHttpRequest, SupplementaryMenuSubmissionReadHttpRequest,
    SupplementaryMenuWorkspacePreviewHttpRequest,
    disable_http, edit_menu_submission_http, export_menu_submissions_http, list_assessments_http,
    list_published_http, pending_review_http, permission_impact_http, publish_http,
    publish_initial_http, published_http, published_workspace_http, read_menu_submissions_http,
    review_decision_http, submit_menu_http, supplementary_menu_http_router, uninstall_http,
    workspace_preview_http,
};
use erpx_agent_server::public::workspace_revision::{PgWorkspaceRevision, WorkspaceDocument};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

type Error = SupplementaryMenuError;

pub(crate) const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
pub(crate) const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
pub(crate) const CONTEXT_PERMISSIONS: HeaderName =
    HeaderName::from_static("x-erpx-context-permissions");
pub(crate) const CONTEXT_ROLES: HeaderName = HeaderName::from_static("x-erpx-context-roles");
pub(crate) const CONTEXT_WORKSPACE_BRANCH: HeaderName =
    HeaderName::from_static("x-erpx-workspace-branch");
pub(crate) const CONTEXT_WORKSPACE_DEPARTMENT: HeaderName =
    HeaderName::from_static("x-erpx-workspace-department");
pub(crate) const MENU_PUBLISH_PERMISSION: &str = "agent.menu.publish";
pub(crate) const MENU_VISIBLE_PREFIX: &str = "agent.menu.visible:";
pub(crate) const MENU_RECORDS_READ_ALL_PERMISSION: &str = "agent.menu.records.read_all";
pub(crate) const MENU_RECORDS_WRITE_ALL_PERMISSION: &str = "agent.menu.records.write_all";
pub(crate) const MENU_MONEY_READ_PERMISSION: &str = "agent.menu.money.read";
pub(crate) const MENU_MONEY_EXPORT_PERMISSION: &str = "agent.menu.money.export";
pub(crate) const MENU_MONEY_WRITE_PERMISSION: &str = "agent.menu.money.write";
pub(crate) const MENU_ORGANIZATION_APPROVE_PERMISSION: &str = "agent.menu.organization_approve";
const MAX_VISIBLE_GRANTS: usize = 512;

fn unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "SUPPLEMENTARY_MENU_UNAVAILABLE",
        "The native supplementary menu service is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "SUPPLEMENTARY_MENU_REQUEST_INVALID",
        "Use one bounded supplementary menu request.",
    )
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unauthenticated,
        "MENU_PUBLISH_UNAUTHENTICATED",
        "Sign in before accessing a supplementary menu workspace.",
    )
}

fn authenticated(base: &MenuPublishContext) -> bool {
    base.actor_id
        .as_deref()
        .is_some_and(|actor| !actor.trim().is_empty())
        && !base.company_id.trim().is_empty()
}

pub(crate) fn single_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    match first {
        Some(value) => Ok(Some(value.to_str().map_err(|_| invalid())?.to_owned())),
        None => Ok(None),
    }
}

fn bounded_role(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

pub(crate) use erpx_agent_server::public::supplementary_menu::MAX_APPROVED_FIELDS;

pub(crate) type ApprovedByScope = BTreeMap<(String, String), BTreeSet<String>>;

pub(crate) fn valid_extension_field(value: &str) -> bool {
    ApprovedFields::new(std::iter::once(value.to_owned())).contains(value)
}

pub(crate) fn sanitize(scoped: ApprovedByScope) -> ApprovedByScope {
    scoped
        .into_iter()
        .filter_map(|((slug, company), fields)| {
            if slug.is_empty() || company.is_empty() {
                return None;
            }
            let fields = ApprovedFields::new(fields).fields().clone();
            (!fields.is_empty()).then_some(((slug, company), fields))
        })
        .collect()
}

pub(crate) fn approved_for(
    scoped: &ApprovedByScope,
    slug: &str,
    company: &str,
) -> BTreeSet<String> {
    scoped
        .get(&(slug.to_owned(), company.to_owned()))
        .cloned()
        .unwrap_or_default()
}

pub(crate) fn parse_roles(value: Option<String>) -> Result<BTreeSet<String>, BusinessError> {
    let mut roles = BTreeSet::new();
    if let Some(value) = value {
        for role in value.split(',') {
            let role = role.trim();
            if !bounded_role(role) || !roles.insert(role.to_owned()) || roles.len() > 64 {
                return Err(invalid());
            }
        }
    }
    Ok(roles)
}

fn parse_permissions(value: Option<String>) -> BTreeSet<String> {
    value
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|permission| !permission.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn permission_set(headers: &HeaderMap) -> Result<BTreeSet<String>, BusinessError> {
    Ok(parse_permissions(single_header(
        headers,
        CONTEXT_PERMISSIONS,
    )?))
}

fn placement(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let value = first.to_str().ok()?;
    (!value.is_empty()
        && value.len() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        }))
    .then(|| value.to_owned())
}

fn placements(headers: &HeaderMap) -> (Option<String>, Option<String>) {
    (
        placement(headers, CONTEXT_WORKSPACE_BRANCH),
        placement(headers, CONTEXT_WORKSPACE_DEPARTMENT),
    )
}

fn bounded_menu_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 180
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

fn visible_grants(permissions: &BTreeSet<String>) -> BTreeSet<String> {
    let grants: BTreeSet<String> = permissions
        .iter()
        .filter_map(|permission| permission.strip_prefix(MENU_VISIBLE_PREFIX))
        .filter(|menu_id| bounded_menu_id(menu_id))
        .map(str::to_owned)
        .collect();
    if grants.len() > MAX_VISIBLE_GRANTS {
        return BTreeSet::new();
    }
    grants
}

fn read_fields(
    definition: &MenuDefinition,
    roles: &BTreeSet<String>,
    export: bool,
) -> BTreeSet<String> {
    let mut materialized = definition.clone();
    materialized.materialize_audiences();
    materialized
        .fields
        .iter()
        .filter(|field| {
            if export {
                field.export_permitted(roles)
            } else {
                field.read_permitted(roles)
            }
        })
        .map(|field| field.name.clone())
        .collect()
}

fn definition_qualifies(
    actor_id: Option<&str>,
    company_id: &str,
    definition: Option<&MenuDefinition>,
    menu_id: &str,
) -> bool {
    !company_id.trim().is_empty()
        && actor_id.is_some_and(|actor| !actor.trim().is_empty())
        && definition.is_some_and(|definition| {
            definition.id == menu_id
                && definition.company_id == company_id
                && definition.state == MenuDefinitionState::Published
        })
}

fn read_context(
    base: &MenuPublishContext,
    permissions: &BTreeSet<String>,
    roles: &BTreeSet<String>,
    definition: Option<&MenuDefinition>,
    menu_id: &str,
    export: bool,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> MenuReadContext {
    let qualifies = definition_qualifies(
        base.actor_id.as_deref(),
        &base.company_id,
        definition,
        menu_id,
    );
    let mut visible_menu_ids = if qualifies {
        base.visible_menu_ids.clone()
    } else {
        BTreeSet::new()
    };
    let mut read_authorized_fields = BTreeSet::new();
    let mut export_authorized_fields = BTreeSet::new();
    if let Some(definition) = definition.filter(|_| qualifies) {
        let authorized = read_fields(definition, roles, export);
        if !authorized.is_empty() || visible_menu_ids.contains("*") {
            visible_menu_ids.insert(menu_id.to_owned());
        }
        if export {
            export_authorized_fields = authorized;
        } else {
            read_authorized_fields = authorized;
        }
    }
    MenuReadContext {
        actor_id: base.actor_id.clone(),
        company_id: base.company_id.clone(),
        visible_menu_ids,
        read_all_records: permissions.contains(MENU_RECORDS_READ_ALL_PERMISSION),
        approved_extension_fields: base.approved_extension_fields.clone(),
        actor_roles: roles.clone(),
        read_authorized_fields,
        export_authorized_fields,
        money_read: permissions.contains(MENU_MONEY_READ_PERMISSION),
        money_export: permissions.contains(MENU_MONEY_EXPORT_PERMISSION),
        branch_id: branch_id.map(str::to_owned),
        department_id: department_id.map(str::to_owned),
    }
}

async fn run_submission_read<P: SupplementaryMenuPorts>(
    ports: &mut P,
    base: &MenuPublishContext,
    permissions: &BTreeSet<String>,
    roles: &BTreeSet<String>,
    menu_id: &str,
    expected_version: i64,
    export: bool,
    branch_id: Option<String>,
    department_id: Option<String>,
) -> Result<Vec<VisibleMenuSubmission>, P::Error> {
    let definition = ports.published(menu_id, &base.company_id).await?;
    if let Some(definition) = &definition {
        if definition_qualifies(
            base.actor_id.as_deref(),
            &base.company_id,
            Some(definition),
            menu_id,
        ) {
            require_approved(definition, &base.approved_extension_fields)?;
        }
    }
    let context = read_context(
        base,
        permissions,
        roles,
        definition.as_ref(),
        menu_id,
        export,
        branch_id.as_deref(),
        department_id.as_deref(),
    );
    if export {
        export_menu_submissions_http(ports, &context, menu_id, expected_version).await
    } else {
        read_menu_submissions_http(ports, &context, menu_id, expected_version).await
    }
}

async fn run_permission_impact<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    menu_id: &str,
    input: &MenuPermissionImpactHttpInput,
) -> Result<PermissionImpact, P::Error> {
    let draft = parse_menu_definition(&input.definition, &context.approved_extension_fields)?;
    if draft.id == menu_id && draft.company_id == context.company_id {
        if let Some(current) = ports.published(menu_id, &context.company_id).await? {
            if current.id == menu_id
                && current.company_id == context.company_id
                && current.state != MenuDefinitionState::Published
            {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::NotFound,
                    "MENU_PERMISSION_IMPACT_NO_PUBLISHED_VERSION",
                    "Preview permission impact only after a published version exists to compare against.",
                )
                .into());
            }
        }
    }
    permission_impact_http(ports, context, menu_id, &draft).await
}

async fn run_published_workspace<P: SupplementaryMenuPorts>(
    ports: &mut P,
    base: &MenuPublishContext,
    permissions: &BTreeSet<String>,
    roles: &BTreeSet<String>,
    menu_id: &str,
    document: Option<WorkspaceDocument>,
    branch_id: Option<String>,
    department_id: Option<String>,
) -> Result<Option<PublishedWorkspace>, P::Error> {
    if !authenticated(base) {
        return Err(unauthenticated().into());
    }
    let Some(definition) = ports.published(menu_id, &base.company_id).await? else {
        return Ok(None);
    };
    if !definition_qualifies(
        base.actor_id.as_deref(),
        &base.company_id,
        Some(&definition),
        menu_id,
    ) || !visible_for_read(&definition, roles, &base.visible_menu_ids)
    {
        return Ok(None);
    }
    require_approved(&definition, &base.approved_extension_fields)?;
    let Some(document) = document else {
        return Ok(None);
    };
    if document.company_id != base.company_id || document.menu_id != menu_id {
        return Ok(None);
    }
    let actor_id = base.actor_id.clone().unwrap_or_default();
    let read_all_records = permissions.contains(MENU_RECORDS_READ_ALL_PERMISSION);
    let rows = ports
        .stored_submissions_scoped(
            menu_id,
            &base.company_id,
            definition.version,
            MENU_SUBMISSION_READ_LIMIT,
            Some(&actor_id),
            read_all_records,
            branch_id.as_deref(),
            department_id.as_deref(),
        )
        .await?;
    let latest = rows.into_iter().max_by_key(|row| row.id);
    let (record_actor_id, record_branch_id, record_department_id, stored_values) = match latest {
        Some(row) => (row.actor_id, row.branch_id, row.department_id, row.values),
        None => (
            actor_id.clone(),
            branch_id.clone(),
            department_id.clone(),
            BTreeMap::new(),
        ),
    };
    let input = WorkspaceProjectionInput {
        company_id: base.company_id.clone(),
        expected_menu_version: definition.version,
        expected_document_version: document.version,
        approved_extension_fields: base.approved_extension_fields.clone(),
        actor_roles: roles.clone(),
        authorized_fields: read_fields(&definition, roles, false),
        money_allowed: permissions.contains(MENU_MONEY_READ_PERMISSION),
        actor_id: base.actor_id.clone(),
        read_all_records,
        branch_id: branch_id.clone(),
        department_id: department_id.clone(),
        record_actor_id,
        record_branch_id,
        record_department_id,
        record_version: definition.version,
        stored_values,
    };
    let page_id = match project_workspace_view(&document, &definition, &input) {
        Ok(view) => match view.pages.first() {
            Some(page) => page.id.clone(),
            None => return Ok(None),
        },
        Err(error) if error.code == "WORKSPACE_PROJECTION_NOT_FOUND" => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut derived = base.clone();
    derived.visible_menu_ids.insert(menu_id.to_owned());
    published_workspace_http(ports, &derived, menu_id, &document, &input, &page_id).await
}

fn preview_field_access(
    definition: &MenuDefinition,
    roles: &BTreeSet<String>,
    money_read: bool,
) -> BTreeMap<String, FieldAccess> {
    let mut materialized = definition.clone();
    materialized.materialize_audiences();
    materialized
        .fields
        .iter()
        .filter(|field| field.read_permitted(roles))
        .filter(|field| field.kind != MenuFieldKind::Money || money_read)
        .map(|field| {
            (
                field.name.clone(),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            )
        })
        .collect()
}

async fn run_workspace_preview<P: SupplementaryMenuPorts>(
    ports: &mut P,
    base: &MenuPublishContext,
    permissions: &BTreeSet<String>,
    roles: &BTreeSet<String>,
    menu_id: &str,
    document: Option<WorkspaceDocument>,
) -> Result<Option<ProjectedWorkspaceDocument>, P::Error> {
    if !authenticated(base) {
        return Err(unauthenticated().into());
    }
    if !base.has_publish_permission {
        return Ok(None);
    }
    let definition = match ports.published(menu_id, &base.company_id).await? {
        Some(definition) => Some(definition),
        None => match ports.pending_review(menu_id, &base.company_id).await? {
            Some((definition, _gate)) => Some(definition),
            None => None,
        },
    };
    let Some(definition) = definition else {
        return Ok(None);
    };
    if definition.id != menu_id
        || definition.company_id != base.company_id
        || definition.state == MenuDefinitionState::Disabled
    {
        return Ok(None);
    }
    require_approved(&definition, &base.approved_extension_fields)?;
    let Some(document) = document else {
        return Ok(None);
    };
    if document.company_id != base.company_id
        || document.menu_id != menu_id
        || document.state != MenuDefinitionState::Draft
    {
        return Ok(None);
    }
    let money_read = permissions.contains(MENU_MONEY_READ_PERMISSION);
    let approved = ApprovedFields::new(base.approved_extension_fields.iter().cloned());
    let access = preview_field_access(&definition, roles, money_read);
    let projected: ProjectedSchema = project_schema(&definition, &approved, &access, money_read)?;
    let input = WorkspacePreviewInput {
        company_id: base.company_id.clone(),
        expected_menu_version: definition.version,
        expected_document_version: document.version,
        approved_extension_fields: base.approved_extension_fields.clone(),
        actor_roles: roles.clone(),
        authorized_fields: read_fields(&definition, roles, false),
        money_allowed: money_read,
    };
    let mut derived = base.clone();
    derived.visible_menu_ids.insert(menu_id.to_owned());
    workspace_preview_http(ports, &derived, menu_id, &document, &projected, &input).await
}

fn require_approved(
    definition: &MenuDefinition,
    approved: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    validate_menu_definition(definition, approved)
}

fn stored_author(actor_id: Option<&str>) -> Option<String> {
    actor_id.and_then(|actor| {
        let actor = actor.trim();
        (!actor.is_empty()).then(|| actor.to_owned())
    })
}

fn pending_hidden(context: &MenuPublishContext) -> bool {
    !context.has_publish_permission
        && context
            .actor_id
            .as_deref()
            .is_some_and(|actor| !actor.trim().is_empty())
        && !context.company_id.trim().is_empty()
}

fn permitted_fields(definition: &MenuDefinition, roles: &BTreeSet<String>) -> BTreeSet<String> {
    definition
        .fields
        .iter()
        .filter(|field| field.write_permitted(roles))
        .map(|field| field.name.clone())
        .collect()
}

fn visible_for_read(
    definition: &MenuDefinition,
    roles: &BTreeSet<String>,
    visible_menu_ids: &BTreeSet<String>,
) -> bool {
    definition.state == MenuDefinitionState::Published
        && (visible_menu_ids.contains("*")
            || visible_menu_ids.contains(&definition.id)
            || !read_fields(definition, roles, false).is_empty())
}

fn redact_published(
    definition: MenuDefinition,
    menu_id: &str,
    company_id: &str,
    roles: &BTreeSet<String>,
    visible_menu_ids: &BTreeSet<String>,
    money_read: bool,
) -> Option<MenuDefinition> {
    if definition.id != menu_id || definition.company_id != company_id {
        return None;
    }
    if !visible_for_read(&definition, roles, visible_menu_ids) {
        return None;
    }
    let readable = read_fields(&definition, roles, false);
    let mut definition = definition;
    definition.fields.retain(|field| {
        readable.contains(&field.name) && (money_read || field.kind != MenuFieldKind::Money)
    });
    for field in &mut definition.fields {
        field.default = None;
        field.audience.clear();
        field.read_audience.clear();
        field.export_audience.clear();
    }
    Some(definition)
}

async fn collect_published_page<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    roles: &BTreeSet<String>,
    after_id: Option<String>,
    money_read: bool,
) -> Result<MenuPublishedListPage, P::Error> {
    let mut derived = context.clone();
    let mut scan_after = after_id.as_deref().map(str::to_owned);
    let mut scanned = 0usize;
    while scanned < MENU_PUBLISHED_MAX_BATCHES {
        scanned += 1;
        let batch = ports
            .list_published(
                &context.company_id,
                scan_after.as_deref(),
                MENU_PUBLISHED_RAW_BATCH,
            )
            .await?;
        if batch.is_empty() {
            break;
        }
        let fetched = batch.len();
        let last_raw = batch
            .last()
            .map(|definition| definition.id.clone())
            .unwrap_or_default();
        for definition in &batch {
            if definition.company_id == context.company_id
                && definition.state == MenuDefinitionState::Published
                && visible_for_read(definition, roles, &context.visible_menu_ids)
            {
                derived.visible_menu_ids.insert(definition.id.clone());
            }
        }
        scan_after = Some(last_raw);
        if fetched < MENU_PUBLISHED_RAW_BATCH {
            break;
        }
    }
    let mut items: Vec<MenuPublishedSummary> = Vec::new();
    let mut internal_after = after_id;
    let mut exhausted = false;
    let mut batches = 0usize;
    while items.len() < MENU_PUBLISHED_PAGE_SIZE {
        if batches >= MENU_PUBLISHED_MAX_BATCHES {
            break;
        }
        batches += 1;
        let batch = list_published_http(
            ports,
            &derived,
            internal_after.as_deref(),
            MENU_PUBLISHED_RAW_BATCH,
        )
        .await?;
        if batch.is_empty() {
            exhausted = true;
            break;
        }
        let fetched = batch.len();
        let last_raw = batch
            .last()
            .map(|definition| definition.id.clone())
            .unwrap_or_default();
        for definition in batch {
            let id = definition.id.clone();
            if let Some(redacted) = redact_published(
                definition,
                &id,
                &context.company_id,
                roles,
                &derived.visible_menu_ids,
                money_read,
            ) {
                items.push(MenuPublishedSummary {
                    id: redacted.id,
                    title: redacted.title,
                    version: redacted.version,
                });
                if items.len() >= MENU_PUBLISHED_PAGE_SIZE {
                    break;
                }
            }
        }
        internal_after = Some(last_raw);
        if items.len() >= MENU_PUBLISHED_PAGE_SIZE {
            break;
        }
        if fetched < MENU_PUBLISHED_RAW_BATCH {
            exhausted = true;
            break;
        }
    }
    if !exhausted && items.is_empty() {
        return Err(unavailable().into());
    }
    let next_cursor = if exhausted {
        None
    } else {
        items.last().map(|item| encode_menu_cursor(&item.id))
    };
    Ok(MenuPublishedListPage { items, next_cursor })
}

fn submission_field_not_permitted() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Forbidden,
        "MENU_SUBMISSION_FIELD_NOT_PERMITTED",
        "The submission includes a field that the actor may not set.",
    )
}

fn authorized_fields(
    definition: &MenuDefinition,
    roles: &BTreeSet<String>,
) -> Result<BTreeSet<String>, BusinessError> {
    let permitted = permitted_fields(definition, roles);
    if permitted.is_empty() {
        return Err(submission_field_not_permitted());
    }
    Ok(permitted)
}

fn derive_write_authorized(
    context: &mut MenuSubmissionContext,
    definition: Option<&MenuDefinition>,
    menu_id: &str,
) -> Result<(), BusinessError> {
    let Some(definition) = definition else {
        return Ok(());
    };
    if !definition_qualifies(
        context.actor_id.as_deref(),
        &context.company_id,
        Some(definition),
        menu_id,
    ) {
        return Ok(());
    }
    require_approved(definition, &context.approved_extension_fields)?;
    context.authorized_fields = authorized_fields(definition, &context.actor_roles)?;
    Ok(())
}

pub struct SupplementaryMenuBackend {
    holdings: BTreeMap<String, DatabasePool>,
    approved_extension_fields: ApprovedByScope,
}

impl SupplementaryMenuBackend {
    pub fn new(
        holdings: impl IntoIterator<Item = (String, DatabasePool)>,
        approved_extension_fields: ApprovedByScope,
    ) -> Self {
        Self {
            holdings: holdings.into_iter().collect(),
            approved_extension_fields: sanitize(approved_extension_fields),
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
    ) -> Result<MenuPublishContext, BusinessError> {
        let company_id = single_header(headers, CONTEXT_COMPANY)?.unwrap_or_default();
        let permissions = permission_set(headers)?;
        let approver_roles = parse_roles(single_header(headers, CONTEXT_ROLES)?)?;
        Ok(MenuPublishContext {
            actor_id: single_header(headers, CONTEXT_USER)?,
            approved_extension_fields: approved_for(
                &self.approved_extension_fields,
                holding_slug,
                &company_id,
            ),
            company_id,
            has_publish_permission: permissions.contains(MENU_PUBLISH_PERMISSION),
            money_write: permissions.contains(MENU_MONEY_WRITE_PERMISSION),
            visible_menu_ids: visible_grants(&permissions),
            organization_approver: permissions.contains(MENU_ORGANIZATION_APPROVE_PERMISSION)
                || approver_roles.contains("holding_owner"),
            approver_roles,
            author_id: None,
        })
    }

    fn submission_context(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
    ) -> Result<MenuSubmissionContext, BusinessError> {
        let company_id = single_header(headers, CONTEXT_COMPANY)?.unwrap_or_default();
        let permissions = permission_set(headers)?;
        Ok(MenuSubmissionContext {
            actor_id: single_header(headers, CONTEXT_USER)?,
            approved_extension_fields: approved_for(
                &self.approved_extension_fields,
                holding_slug,
                &company_id,
            ),
            company_id,
            actor_roles: parse_roles(single_header(headers, CONTEXT_ROLES)?)?,
            authorized_fields: BTreeSet::new(),
            money_write: permissions.contains(MENU_MONEY_WRITE_PERMISSION),
            write_all_records: permissions.contains(MENU_RECORDS_WRITE_ALL_PERMISSION),
            branch_id: placement(headers, CONTEXT_WORKSPACE_BRANCH),
            department_id: placement(headers, CONTEXT_WORKSPACE_DEPARTMENT),
        })
    }
}

impl SupplementaryMenuHttpBackend for SupplementaryMenuBackend {
    fn publish_initial<'a>(
        &'a self,
        request: SupplementaryMenuPublishHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let menu_id =
                parse_menu_definition(&request.input.draft, &context.approved_extension_fields)?
                    .id;
            let input = request.input;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let mut context = context.clone();
                    let menu_id = menu_id.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        let pending = ports
                            .pending_review(&menu_id, &context.company_id)
                            .await?;
                        if let Some(author_id) = pending.as_ref().and_then(|(_, gate)| {
                            stored_author(gate.actor_id.as_deref())
                        }) {
                            context.author_id = Some(author_id);
                        }
                        publish_initial_http(&mut ports, &context, &input).await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn publish<'a>(
        &'a self,
        request: SupplementaryMenuPublishHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let input = request.input;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        publish_http(&mut ports, &context, &input).await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn pending_review<'a>(
        &'a self,
        request: SupplementaryMenuPendingReviewHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Option<(MenuDefinition, MenuPublishGate)>> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            if pending_hidden(&context) {
                return Ok(None);
            }
            let menu_id = request.menu_id.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        match pending_review_http(&mut ports, &context, &menu_id).await? {
                            Some((definition, gate)) => {
                                if definition.id != menu_id
                                    || definition.company_id != context.company_id
                                {
                                    Ok(None)
                                } else {
                                    require_approved(
                                        &definition,
                                        &context.approved_extension_fields,
                                    )?;
                                    Ok(Some((definition, gate)))
                                }
                            }
                            None => Ok(None),
                        }
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn assessments<'a>(
        &'a self,
        request: SupplementaryMenuAssessmentsHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Vec<MenuPublishGate>> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let menu_id = request.menu_id.to_owned();
            let limit = request.limit;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        list_assessments_http(&mut ports, &context, &menu_id, limit).await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn published<'a>(
        &'a self,
        request: SupplementaryMenuPublishedHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Option<MenuDefinition>> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let roles = parse_roles(single_header(request.headers, CONTEXT_ROLES)?)?;
            let money_read =
                permission_set(request.headers)?.contains(MENU_MONEY_READ_PERMISSION);
            let menu_id = request.menu_id.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let roles = roles.clone();
                    let money_read = money_read;
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        let mut derived = context.clone();
                        match ports.published(&menu_id, &context.company_id).await {
                            Ok(Some(definition))
                                if definition.id == menu_id
                                    && definition.company_id == context.company_id
                                    && visible_for_read(
                                        &definition,
                                        &roles,
                                        &context.visible_menu_ids,
                                    ) =>
                            {
                                derived.visible_menu_ids.insert(menu_id.clone());
                            }
                            _ => {}
                        }
                        let definition = published_http(&mut ports, &derived, &menu_id).await?;
                        Ok(definition.and_then(|definition| {
                            redact_published(
                                definition,
                                &menu_id,
                                &context.company_id,
                                &roles,
                                &derived.visible_menu_ids,
                                money_read,
                            )
                        }))
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn published_workspace<'a>(
        &'a self,
        request: SupplementaryMenuPublishedWorkspaceHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Option<PublishedWorkspace>> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            if !authenticated(&context) {
                return Err(unauthenticated());
            }
            let permissions = permission_set(request.headers)?;
            let roles = parse_roles(single_header(request.headers, CONTEXT_ROLES)?)?;
            let (branch_id, department_id) = placements(request.headers);
            let menu_id = request.menu_id.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let permissions = permissions.clone();
                    let roles = roles.clone();
                    let branch_id = branch_id.clone();
                    let department_id = department_id.clone();
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let document = {
                            let mut revisions = PgWorkspaceRevision::new(&mut *connection);
                            let record = revisions
                                .active_by_menu(&context.company_id, &menu_id)
                                .await?;
                            record.map(|record| record.document)
                        };
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        run_published_workspace(
                            &mut ports,
                            &context,
                            &permissions,
                            &roles,
                            &menu_id,
                            document,
                            branch_id,
                            department_id,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn workspace_preview<'a>(
        &'a self,
        request: SupplementaryMenuWorkspacePreviewHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Option<ProjectedWorkspaceDocument>> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            if !authenticated(&context) {
                return Err(unauthenticated());
            }
            if !context.has_publish_permission {
                return Ok(None);
            }
            let permissions = permission_set(request.headers)?;
            let roles = parse_roles(single_header(request.headers, CONTEXT_ROLES)?)?;
            let menu_id = request.menu_id.to_owned();
            let version = request.version;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let permissions = permissions.clone();
                    let roles = roles.clone();
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let document = {
                            let mut revisions = PgWorkspaceRevision::new(&mut *connection);
                            let record = revisions
                                .revision_by_menu_version(&context.company_id, &menu_id, version)
                                .await?;
                            record.map(|record| record.document)
                        };
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        run_workspace_preview(
                            &mut ports,
                            &context,
                            &permissions,
                            &roles,
                            &menu_id,
                            document,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn list_published<'a>(
        &'a self,
        request: SupplementaryMenuPublishedListHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishedListPage> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let roles = parse_roles(single_header(request.headers, CONTEXT_ROLES)?)?;
            let money_read =
                permission_set(request.headers)?.contains(MENU_MONEY_READ_PERMISSION);
            let after_id = request.after_id.map(str::to_owned);
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let roles = roles.clone();
                    let money_read = money_read;
                    let after_id = after_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        collect_published_page(&mut ports, &context, &roles, after_id, money_read)
                            .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn review_decision<'a>(
        &'a self,
        request: SupplementaryMenuReviewDecisionHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let menu_id = request.menu_id.to_owned();
            let input = request.input;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let menu_id = menu_id.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        review_decision_http(&mut ports, &context, &menu_id, &input).await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn permission_impact<'a>(
        &'a self,
        request: SupplementaryMenuPermissionImpactHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, PermissionImpact> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let menu_id = request.menu_id.to_owned();
            let input = request.input;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let menu_id = menu_id.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        run_permission_impact(&mut ports, &context, &menu_id, &input).await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn disable<'a>(
        &'a self,
        request: SupplementaryMenuLifecycleHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuDefinition> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let menu_id = request.menu_id.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        disable_http(&mut ports, &context, &menu_id).await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn uninstall<'a>(
        &'a self,
        request: SupplementaryMenuLifecycleHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, bool> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.context(request.headers, request.holding_slug)?;
            let menu_id = request.menu_id.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        uninstall_http(&mut ports, &context, &menu_id).await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn submit<'a>(
        &'a self,
        request: SupplementaryMenuSubmissionHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, ValidatedMenuSubmission> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.submission_context(request.headers, request.holding_slug)?;
            let menu_id = request.menu_id.to_owned();
            let input = request.input;
            let key = request.key.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let menu_id = menu_id.clone();
                    let input = input.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        let mut context = context;
                        let definition = ports.published(&menu_id, &context.company_id).await?;
                        derive_write_authorized(&mut context, definition.as_ref(), &menu_id)?;
                        submit_menu_http(&mut ports, &context, &menu_id, &input, &key).await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn edit_submission<'a>(
        &'a self,
        request: SupplementaryMenuSubmissionEditHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, ValidatedMenuSubmission> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let context = self.submission_context(request.headers, request.holding_slug)?;
            let menu_id = request.menu_id.to_owned();
            let submission_id = request.submission_id;
            let input = request.input;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let context = context.clone();
                    let menu_id = menu_id.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        let mut context = context;
                        let definition = ports.published(&menu_id, &context.company_id).await?;
                        derive_write_authorized(&mut context, definition.as_ref(), &menu_id)?;
                        edit_menu_submission_http(
                            &mut ports,
                            &context,
                            &menu_id,
                            submission_id,
                            &input,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn list_submissions<'a>(
        &'a self,
        request: SupplementaryMenuSubmissionReadHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Vec<VisibleMenuSubmission>> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let base = self.context(request.headers, request.holding_slug)?;
            let permissions = permission_set(request.headers)?;
            let roles = parse_roles(single_header(request.headers, CONTEXT_ROLES)?)?;
            let (branch_id, department_id) = placements(request.headers);
            let menu_id = request.menu_id.to_owned();
            let expected_version = request.expected_version;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let base = base.clone();
                    let permissions = permissions.clone();
                    let roles = roles.clone();
                    let branch_id = branch_id.clone();
                    let department_id = department_id.clone();
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        run_submission_read(
                            &mut ports,
                            &base,
                            &permissions,
                            &roles,
                            &menu_id,
                            expected_version,
                            false,
                            branch_id,
                            department_id,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn export_submissions<'a>(
        &'a self,
        request: SupplementaryMenuSubmissionReadHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Vec<VisibleMenuSubmission>> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let base = self.context(request.headers, request.holding_slug)?;
            let permissions = permission_set(request.headers)?;
            let roles = parse_roles(single_header(request.headers, CONTEXT_ROLES)?)?;
            let (branch_id, department_id) = placements(request.headers);
            let menu_id = request.menu_id.to_owned();
            let expected_version = request.expected_version;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let base = base.clone();
                    let permissions = permissions.clone();
                    let roles = roles.clone();
                    let branch_id = branch_id.clone();
                    let department_id = department_id.clone();
                    let menu_id = menu_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(&mut *connection);
                        run_submission_read(
                            &mut ports,
                            &base,
                            &permissions,
                            &roles,
                            &menu_id,
                            expected_version,
                            true,
                            branch_id,
                            department_id,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }
}

pub fn supplementary_menu_router(
    backend: Arc<dyn SupplementaryMenuHttpBackend>,
    targets: Vec<(String, String, String)>,
) -> Result<Router, BusinessError> {
    supplementary_menu_http_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin)| SupplementaryMenuHttpTarget {
                host,
                holding_slug,
                origin,
                backend: backend.clone(),
            })
            .collect(),
    )
}

#[cfg(test)]
mod submission_context_tests {
    use super::{
        ApprovedFields, MenuPublishContext, SupplementaryMenuBackend, authorized_fields,
        collect_published_page, definition_qualifies, derive_write_authorized, parse_permissions,
        parse_roles, pending_hidden, permitted_fields, placements, read_context, redact_published,
        preview_field_access, require_approved, run_permission_impact, run_published_workspace,
        run_submission_read, run_workspace_preview, sanitize, stored_author,
        valid_extension_field, visible_grants,
    };
    use erpx_agent_server::public::supplementary_menu::{
        MenuDefinition, MenuDefinitionState, MenuDraftRecord, MenuField, MenuFieldKind,
        MenuPublishGate, MenuStorageBinding,
        StoredMenuSubmission, SupplementaryMenuPorts, decode_menu_cursor,
    };
    use erpx_agent_server::public::supplementary_menu_http::MenuPermissionImpactHttpInput;
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, HeaderValue};
    use std::collections::BTreeSet;

    fn field(name: &str, audience: &[&str]) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: audience.iter().map(|tag| (*tag).to_owned()).collect(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: format!("menu.{name}"),
        }
    }

    fn definition() -> MenuDefinition {
        MenuDefinition {
            id: "menu-1".to_owned(),
            company_id: "co-1".to_owned(),
            title: "Menu".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "menu_items".to_owned(),
            },
            fields: vec![
                field("note", &[]),
                field("hours", &["managers"]),
                field("audit", &["auditors"]),
            ],
        }
    }

    fn set(values: &[&str]) -> BTreeSet<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn roles_default_to_empty_and_parse_bounded_set() {
        assert_eq!(parse_roles(None).unwrap(), BTreeSet::new());
        assert_eq!(
            parse_roles(Some("managers, auditors".to_owned())).unwrap(),
            set(&["auditors", "managers"])
        );
    }

    #[test]
    fn roles_reject_duplicates_blanks_and_oversize() {
        assert!(parse_roles(Some("managers,managers".to_owned())).is_err());
        assert!(parse_roles(Some(String::new())).is_err());
        assert!(parse_roles(Some("a b".to_owned())).is_err());
        let oversize = (0..65)
            .map(|index| format!("r{index}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_roles(Some(oversize)).is_err());
    }

    #[test]
    fn submission_context_ignores_client_authorized_fields() {
        let backend = SupplementaryMenuBackend::new([], std::collections::BTreeMap::new());
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-user"),
            HeaderValue::from_static("u-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-roles"),
            HeaderValue::from_static("managers"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-authorized-fields"),
            HeaderValue::from_static("audit,hours"),
        );
        let context = backend.submission_context(&headers, "acme").unwrap();
        assert_eq!(context.actor_id.as_deref(), Some("u-1"));
        assert_eq!(context.company_id, "co-1");
        assert_eq!(context.actor_roles, set(&["managers"]));
        assert_eq!(context.authorized_fields, BTreeSet::new());
    }

    #[test]
    fn publish_context_derives_approver_from_trusted_headers_only() {
        let backend = SupplementaryMenuBackend::new([], std::collections::BTreeMap::new());
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-user"),
            HeaderValue::from_static("approver-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-permissions"),
            HeaderValue::from_static("agent.menu.publish,agent.menu.organization_approve"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-roles"),
            HeaderValue::from_static("auditors,managers"),
        );
        let context = backend.context(&headers, "acme").unwrap();
        assert_eq!(context.actor_id.as_deref(), Some("approver-1"));
        assert_eq!(context.approver_roles, set(&["auditors", "managers"]));
        assert!(context.organization_approver);
        assert_eq!(context.author_id, None);
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-user"),
            HeaderValue::from_static("editor-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-permissions"),
            HeaderValue::from_static("agent.menu.publish"),
        );
        let context = backend.context(&headers, "acme").unwrap();
        assert_eq!(context.approver_roles, BTreeSet::new());
        assert!(!context.organization_approver);
        assert_eq!(context.author_id, None);
    }

    #[test]
    fn publish_context_organization_approver_from_holding_owner_role_only() {
        let backend = SupplementaryMenuBackend::new([], std::collections::BTreeMap::new());
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-user"),
            HeaderValue::from_static("owner-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-permissions"),
            HeaderValue::from_static("agent.menu.publish"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-roles"),
            HeaderValue::from_static("holding_owner"),
        );
        let context = backend.context(&headers, "acme").unwrap();
        assert!(context.organization_approver);
        assert_eq!(context.approver_roles, set(&["holding_owner"]));
        assert_eq!(context.author_id, None);
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-user"),
            HeaderValue::from_static("admin-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-permissions"),
            HeaderValue::from_static("agent.menu.publish"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-roles"),
            HeaderValue::from_static("it_admin"),
        );
        let context = backend.context(&headers, "acme").unwrap();
        assert!(!context.organization_approver);
        assert_eq!(context.author_id, None);
        let headers = HeaderMap::new();
        let context = backend.context(&headers, "acme").unwrap();
        assert!(!context.organization_approver);
        assert!(!context.has_publish_permission);
        assert_eq!(context.approver_roles, BTreeSet::new());
        assert_eq!(context.author_id, None);
    }

    #[test]
    fn stored_author_keeps_only_nonblank_actor() {
        assert_eq!(stored_author(Some("editor-1")), Some("editor-1".to_owned()));
        assert_eq!(
            stored_author(Some("  editor-1  ")),
            Some("editor-1".to_owned())
        );
        assert_eq!(stored_author(Some("")), None);
        assert_eq!(stored_author(Some("  ")), None);
        assert_eq!(stored_author(None), None);
    }

    #[test]
    fn permitted_fields_follow_audience_against_roles() {
        let definition = definition();
        assert_eq!(
            permitted_fields(&definition, &BTreeSet::new()),
            set(&["note"])
        );
        assert_eq!(
            permitted_fields(&definition, &set(&["managers"])),
            set(&["hours", "note"])
        );
        assert_eq!(
            permitted_fields(&definition, &set(&["auditors", "managers"])),
            set(&["audit", "hours", "note"])
        );
    }

    #[test]
    fn approved_fields_are_scoped_to_exact_holding_and_company() {
        use super::approved_for;
        use std::collections::BTreeMap;
        let scoped =
            BTreeMap::from([(("acme".to_owned(), "co-1".to_owned()), set(&["shift.note"]))]);
        assert_eq!(approved_for(&scoped, "acme", "co-1"), set(&["shift.note"]));
        assert_eq!(approved_for(&scoped, "acme", "co-2"), BTreeSet::new());
        assert_eq!(approved_for(&scoped, "northstar", "co-1"), BTreeSet::new());
        assert_eq!(approved_for(&scoped, "acme", ""), BTreeSet::new());
    }

    #[test]
    fn constructor_drops_core_and_malformed_approved_fields() {
        use std::collections::BTreeMap;
        let backend = SupplementaryMenuBackend::new(
            [],
            BTreeMap::from([(
                ("acme".to_owned(), "co-1".to_owned()),
                set(&[
                    "core.shift.note",
                    "Shift.Note",
                    "shift..note",
                    "shift.note-",
                    "",
                    "shift.note",
                ]),
            )]),
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        let context = backend.context(&headers, "acme").unwrap();
        assert_eq!(context.approved_extension_fields, set(&["shift.note"]));
        let other = backend.context(&headers, "northstar").unwrap();
        assert_eq!(other.approved_extension_fields, BTreeSet::new());
        let unknown_company = backend.context(&headers, "acme").unwrap();
        assert_eq!(unknown_company.company_id, "co-1");
    }

    #[test]
    fn oversize_approved_scope_is_dropped_entirely() {
        use std::collections::BTreeMap;
        let fields: BTreeSet<String> = (0..101).map(|index| format!("shift.f{index:03}")).collect();
        let backend = SupplementaryMenuBackend::new(
            [],
            BTreeMap::from([(("acme".to_owned(), "co-1".to_owned()), fields)]),
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        let context = backend.context(&headers, "acme").unwrap();
        assert_eq!(context.approved_extension_fields, BTreeSet::new());
        let submission = backend.submission_context(&headers, "acme").unwrap();
        assert_eq!(submission.approved_extension_fields, BTreeSet::new());
    }

    #[test]
    fn approved_scope_at_limit_is_retained() {
        use std::collections::BTreeMap;
        let fields: BTreeSet<String> = (0..100).map(|index| format!("shift.f{index:03}")).collect();
        let backend = SupplementaryMenuBackend::new(
            [],
            BTreeMap::from([(("acme".to_owned(), "co-1".to_owned()), fields)]),
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        let context = backend.context(&headers, "acme").unwrap();
        assert_eq!(context.approved_extension_fields.len(), 100);
    }

    #[test]
    fn valid_extension_field_matches_shared_registry() {
        let cases: Vec<(String, bool)> = vec![
            ("shift.note".to_owned(), true),
            ("a".to_owned(), true),
            ("a1.b_c-d".to_owned(), true),
            ("score.note".to_owned(), true),
            ("shift.core_note".to_owned(), false),
            ("shift.notecore".to_owned(), true),
            ("core".to_owned(), false),
            ("core.note".to_owned(), false),
            ("core_shift.note".to_owned(), false),
            ("core-shift.note".to_owned(), false),
            ("core_note".to_owned(), false),
            ("shift.core".to_owned(), false),
            ("shift.core.note".to_owned(), false),
            ("a.core.b".to_owned(), false),
            ("".to_owned(), false),
            ("Shift.note".to_owned(), false),
            ("shift.Note".to_owned(), false),
            ("shift..note".to_owned(), false),
            ("shift.note-".to_owned(), false),
            ("shift.note.".to_owned(), false),
            ("shift.note_".to_owned(), false),
            ("1shift.note".to_owned(), false),
            ("_shift.note".to_owned(), false),
            ("-shift.note".to_owned(), false),
            (".shift.note".to_owned(), false),
            ("shift note".to_owned(), false),
            ("shift.note!".to_owned(), false),
            (format!("a{}", "b".repeat(79)), true),
            (format!("a{}", "b".repeat(80)), false),
        ];
        for (value, expected) in &cases {
            assert_eq!(valid_extension_field(value), *expected, "{value}");
            assert_eq!(
                ApprovedFields::new(std::iter::once(value.clone())).contains(value),
                *expected,
                "{value}"
            );
        }
    }

    #[test]
    fn sanitize_strips_core_paths_and_keeps_owner_scope() {
        use std::collections::BTreeMap;
        let scoped = BTreeMap::from([
            (
                ("acme".to_owned(), "co-1".to_owned()),
                set(&[
                    "shift.note",
                    "shift.core.note",
                    "a.core.b",
                    "core_shift.note",
                    "Bad Field",
                    "shift..note",
                ]),
            ),
            (("acme".to_owned(), "co-2".to_owned()), set(&["core.note"])),
            (
                ("northstar".to_owned(), "co-1".to_owned()),
                set(&["shift.note"]),
            ),
            (("".to_owned(), "co-1".to_owned()), set(&["shift.note"])),
            (("acme".to_owned(), "".to_owned()), set(&["shift.note"])),
        ]);
        assert_eq!(
            sanitize(scoped),
            BTreeMap::from([
                (("acme".to_owned(), "co-1".to_owned()), set(&["shift.note"])),
                (
                    ("northstar".to_owned(), "co-1".to_owned()),
                    set(&["shift.note"])
                ),
            ])
        );
    }

    #[test]
    fn sanitize_filters_before_applying_field_cap() {
        use std::collections::BTreeMap;
        let mut fields: BTreeSet<String> =
            (0..100).map(|index| format!("shift.f{index:03}")).collect();
        fields.insert("Bad Field".to_owned());
        let sanitized = sanitize(BTreeMap::from([(
            ("acme".to_owned(), "co-1".to_owned()),
            fields,
        )]));
        assert_eq!(
            sanitized[&("acme".to_owned(), "co-1".to_owned())].len(),
            100
        );
        let oversize: BTreeSet<String> =
            (0..101).map(|index| format!("shift.f{index:03}")).collect();
        assert!(
            sanitize(BTreeMap::from([(
                ("acme".to_owned(), "co-1".to_owned()),
                oversize
            )]))
            .is_empty()
        );
    }

    #[test]
    fn backend_context_uses_shared_sanitized_registry() {
        use std::collections::BTreeMap;
        let scoped = BTreeMap::from([(
            ("acme".to_owned(), "co-1".to_owned()),
            set(&["shift.note", "shift.core.note", "core.note"]),
        )]);
        let shared = sanitize(scoped.clone());
        let backend = SupplementaryMenuBackend::new([], scoped);
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        let context = backend.context(&headers, "acme").unwrap();
        assert_eq!(context.approved_extension_fields, set(&["shift.note"]));
        assert_eq!(
            context.approved_extension_fields,
            shared[&("acme".to_owned(), "co-1".to_owned())]
        );
        let submission = backend.submission_context(&headers, "acme").unwrap();
        assert_eq!(submission.approved_extension_fields, set(&["shift.note"]));
    }

    #[test]
    fn require_approved_rejects_unapproved_and_core_fields() {
        let base = definition();
        assert!(require_approved(&base, &set(&["menu.note", "menu.hours", "menu.audit"])).is_ok());
        let error = require_approved(&base, &set(&["menu.note", "menu.hours"])).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        let empty = require_approved(&base, &BTreeSet::new()).unwrap_err();
        assert_eq!(empty.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        let mut core = definition();
        core.fields[0].extension_field = "core.note".to_owned();
        let error =
            require_approved(&core, &set(&["core.note", "menu.hours", "menu.audit"])).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
    }

    #[test]
    fn pending_hidden_only_for_authenticated_without_permission() {
        use erpx_agent_server::public::supplementary_menu_http::MenuPublishContext;
        fn context(
            actor_id: Option<&str>,
            company_id: &str,
            has_publish_permission: bool,
        ) -> MenuPublishContext {
            MenuPublishContext {
                actor_id: actor_id.map(str::to_owned),
                company_id: company_id.to_owned(),
                has_publish_permission,
                money_write: false,
                visible_menu_ids: BTreeSet::new(),
                approved_extension_fields: BTreeSet::new(),
                approver_roles: BTreeSet::new(),
                organization_approver: false,
                author_id: None,
            }
        }
        assert!(!pending_hidden(&context(Some("u-1"), "co-1", true)));
        assert!(pending_hidden(&context(Some("u-1"), "co-1", false)));
        assert!(!pending_hidden(&context(None, "co-1", false)));
        assert!(!pending_hidden(&context(Some(""), "co-1", false)));
        assert!(!pending_hidden(&context(Some("u-1"), "", false)));
    }

    #[test]
    fn redact_published_hides_definition_without_readable_fields_or_grant() {
        let mut restricted = definition();
        for field in &mut restricted.fields {
            field.audience = vec!["managers".to_owned()];
        }
        assert!(
            redact_published(
                restricted.clone(),
                "menu-1",
                "co-1",
                &set(&["auditors"]),
                &BTreeSet::new(),
                false
            )
            .is_none()
        );
        assert!(
            redact_published(
                restricted,
                "menu-1",
                "co-1",
                &set(&["managers"]),
                &BTreeSet::new(),
                false
            )
            .is_some()
        );
    }

    #[test]
    fn redact_published_denies_unpublished_for_stale_role_and_grant() {
        for state in [MenuDefinitionState::Disabled, MenuDefinitionState::Draft] {
            let mut unpublished = definition();
            unpublished.state = state;
            assert!(
                redact_published(
                    unpublished.clone(),
                    "menu-1",
                    "co-1",
                    &set(&["managers"]),
                    &BTreeSet::new(),
                    false,
                )
                .is_none(),
                "{state:?}"
            );
            assert!(
                redact_published(
                    unpublished.clone(),
                    "menu-1",
                    "co-1",
                    &set(&["auditors"]),
                    &set(&["menu-1"]),
                    false,
                )
                .is_none(),
                "{state:?}"
            );
            assert!(
                redact_published(
                    unpublished,
                    "menu-1",
                    "co-1",
                    &set(&["auditors"]),
                    &set(&["*"]),
                    false,
                )
                .is_none(),
                "{state:?}"
            );
        }
    }

    #[test]
    fn redact_published_filters_fields_and_requires_identity() {
        let redacted = redact_published(
            definition(),
            "menu-1",
            "co-1",
            &set(&["managers"]),
            &BTreeSet::new(),
            false,
        )
        .unwrap();
        let names: Vec<&str> = redacted
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        assert_eq!(names, vec!["note", "hours"]);
        assert!(
            redact_published(
                definition(),
                "menu-2",
                "co-1",
                &set(&["managers"]),
                &BTreeSet::new(),
                false
            )
            .is_none()
        );
        assert!(
            redact_published(
                definition(),
                "menu-1",
                "co-2",
                &set(&["managers"]),
                &BTreeSet::new(),
                false
            )
            .is_none()
        );
    }

    #[test]
    fn redact_published_shows_read_only_fields_to_read_audience() {
        let mut value = definition();
        value.fields[1].read_audience = vec!["auditors".to_owned()];
        value.fields[2].read_audience = vec!["managers".to_owned()];
        let redacted = redact_published(
            value,
            "menu-1",
            "co-1",
            &set(&["auditors"]),
            &BTreeSet::new(),
            false,
        )
        .unwrap();
        let names: Vec<&str> = redacted
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        assert_eq!(names, vec!["note", "hours"]);
    }

    #[test]
    fn redact_published_hides_money_and_strips_defaults_without_money_read() {
        let mut value = definition();
        value.fields[0].kind = MenuFieldKind::Money;
        value.fields[0].default = Some(serde_json::Value::String("live-value".to_owned()));
        value.fields[1].default = Some(serde_json::Value::String("live-hours".to_owned()));
        let denied = redact_published(
            value.clone(),
            "menu-1",
            "co-1",
            &set(&["managers"]),
            &BTreeSet::new(),
            false,
        )
        .unwrap();
        let names: Vec<&str> = denied
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        assert_eq!(names, vec!["hours"]);
        assert!(denied.fields.iter().all(|field| {
            field.default.is_none()
                && field.audience.is_empty()
                && field.read_audience.is_empty()
                && field.export_audience.is_empty()
        }));
        let allowed = redact_published(
            value,
            "menu-1",
            "co-1",
            &set(&["managers"]),
            &BTreeSet::new(),
            true,
        )
        .unwrap();
        let names: Vec<&str> = allowed
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        assert_eq!(names, vec!["note", "hours"]);
        assert!(allowed.fields.iter().all(|field| field.default.is_none()));
    }

    #[test]
    fn redact_published_shows_granted_menu_without_readable_fields() {
        let mut restricted = definition();
        for field in &mut restricted.fields {
            field.read_audience = vec!["managers".to_owned()];
        }
        let granted = redact_published(
            restricted.clone(),
            "menu-1",
            "co-1",
            &set(&["auditors"]),
            &set(&["menu-1"]),
            false,
        )
        .unwrap();
        assert!(granted.fields.is_empty());
        assert!(
            redact_published(
                restricted,
                "menu-1",
                "co-1",
                &set(&["auditors"]),
                &BTreeSet::new(),
                false
            )
            .is_none()
        );
    }

    #[test]
    fn authorized_fields_denies_actor_without_any_permitted_field() {
        let mut restricted = definition();
        for field in &mut restricted.fields {
            field.audience = vec!["managers".to_owned()];
        }
        let error = authorized_fields(&restricted, &set(&["auditors"])).unwrap_err();
        assert_eq!(error.code, "MENU_SUBMISSION_FIELD_NOT_PERMITTED");
        assert_eq!(
            error.kind,
            erpx_platform_shared_server::public::FailureKind::Forbidden
        );
        assert_eq!(
            authorized_fields(&restricted, &set(&["managers"])).unwrap(),
            set(&["audit", "hours", "note"])
        );
        assert_eq!(
            authorized_fields(&definition(), &BTreeSet::new()).unwrap(),
            set(&["note"])
        );
    }

    struct ListFake {
        published: Vec<MenuDefinition>,
    }

    impl SupplementaryMenuPorts for ListFake {
        type Error = erpx_platform_shared_server::public::BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, Self::Error> {
            Ok(self
                .published
                .iter()
                .find(|value| value.id == menu_id && value.company_id == company_id)
                .cloned())
        }

        async fn list_published(
            &mut self,
            company_id: &str,
            after_id: Option<&str>,
            limit: usize,
        ) -> Result<Vec<MenuDefinition>, Self::Error> {
            let mut values: Vec<MenuDefinition> = self
                .published
                .iter()
                .filter(|value| {
                    value.company_id == company_id
                        && value.state == MenuDefinitionState::Published
                        && after_id.is_none_or(|after| value.id.as_str() > after)
                })
                .cloned()
                .collect();
            values.sort_by(|left, right| left.id.cmp(&right.id));
            values.truncate(limit);
            Ok(values)
        }

        async fn pending_review(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, Self::Error> {
            Ok(None)
        }

        async fn save_pending_review(
            &mut self,
            _draft: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        async fn save_published(
            &mut self,
            _definition: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        async fn save_draft(&mut self, _draft: &MenuDraftRecord) -> Result<(), Self::Error> {
            Ok(())
        }

        async fn load_draft(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, Self::Error> {
            Ok(None)
        }
    }

    fn list_context() -> MenuPublishContext {
        MenuPublishContext {
            actor_id: Some("u-1".to_owned()),
            company_id: "co-1".to_owned(),
            has_publish_permission: false,
            money_write: false,
            visible_menu_ids: BTreeSet::new(),
            approved_extension_fields: set(&["menu.note", "menu.hours", "menu.audit"]),
            approver_roles: BTreeSet::new(),
            organization_approver: false,
            author_id: None,
        }
    }

    fn named_definition(id: &str, title: &str, restricted: bool) -> MenuDefinition {
        let mut value = definition();
        value.id = id.to_owned();
        value.title = title.to_owned();
        if restricted {
            for field in &mut value.fields {
                field.audience = vec!["managers".to_owned()];
            }
        }
        value
    }

    #[tokio::test]
    async fn collect_published_page_filters_denied_and_cursor_encodes_only_visible() {
        let mut menus = vec![named_definition("menu-00-denied", "Denied", true)];
        for index in 1..=25 {
            menus.push(named_definition(
                &format!("menu-{index:02}"),
                &format!("Menu {index}"),
                false,
            ));
            if index == 10 {
                menus.push(named_definition("menu-10x-denied", "Denied mid", true));
            }
        }
        let mut fake = ListFake { published: menus };
        let context = list_context();
        let page = collect_published_page(&mut fake, &context, &BTreeSet::new(), None, false)
            .await
            .unwrap();
        assert_eq!(page.items.len(), 20);
        assert!(page.items.iter().all(|item| !item.id.contains("denied")));
        assert_eq!(page.items.first().unwrap().id, "menu-01");
        let cursor = page.next_cursor.clone().unwrap();
        assert_eq!(
            decode_menu_cursor(&cursor).unwrap(),
            page.items.last().unwrap().id
        );
        assert!(!cursor.contains("denied"));

        let after = decode_menu_cursor(&cursor).unwrap();
        let page2 = collect_published_page(&mut fake, &context, &BTreeSet::new(), Some(after), false)
            .await
            .unwrap();
        assert_eq!(page2.items.len(), 5);
        assert_eq!(page2.items.last().unwrap().id, "menu-25");
        assert!(page2.next_cursor.is_none());
    }

    #[tokio::test]
    async fn collect_published_page_admits_restricted_for_role_and_requires_actor() {
        let mut fake = ListFake {
            published: vec![named_definition("menu-1", "One", true)],
        };
        let context = list_context();
        let denied = collect_published_page(&mut fake, &context, &BTreeSet::new(), None, false)
            .await
            .unwrap();
        assert!(denied.items.is_empty());
        assert!(denied.next_cursor.is_none());
        let allowed = collect_published_page(&mut fake, &context, &set(&["managers"]), None, false)
            .await
            .unwrap();
        assert_eq!(allowed.items.len(), 1);
        let mut anonymous = list_context();
        anonymous.actor_id = None;
        let error = collect_published_page(&mut fake, &anonymous, &BTreeSet::new(), None, false)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_UNAUTHENTICATED");
    }

    #[tokio::test]
    async fn collect_published_page_shows_read_only_and_granted_menus() {
        fn read_only(id: &str) -> MenuDefinition {
            let mut value = named_definition(id, id, true);
            for field in &mut value.fields {
                field.read_audience = vec!["auditors".to_owned()];
            }
            value
        }
        fn unreadable(id: &str) -> MenuDefinition {
            let mut value = named_definition(id, id, true);
            for field in &mut value.fields {
                field.read_audience = vec!["managers".to_owned()];
            }
            value
        }
        let mut fake = ListFake {
            published: vec![
                read_only("menu-a-readonly"),
                unreadable("menu-b-granted"),
                unreadable("menu-c-denied"),
            ],
        };
        let mut context = list_context();
        context.visible_menu_ids = set(&["menu-b-granted"]);
        let page = collect_published_page(&mut fake, &context, &set(&["auditors"]), None, false)
            .await
            .unwrap();
        let ids: Vec<&str> = page.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["menu-a-readonly", "menu-b-granted"]);
        assert!(page.next_cursor.is_none());
    }

    fn context_headers(permissions: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-user"),
            HeaderValue::from_static("u-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        if let Some(permissions) = permissions {
            headers.insert(
                HeaderName::from_static("x-erpx-context-permissions"),
                HeaderValue::from_str(permissions).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn context_derives_visible_grants_from_permissions() {
        let backend = SupplementaryMenuBackend::new([], std::collections::BTreeMap::new());
        let headers = context_headers(Some(
            "agent.menu.publish,agent.menu.visible:menu-1, agent.menu.visible:menu-2,other.read",
        ));
        let context = backend.context(&headers, "acme").unwrap();
        assert!(context.has_publish_permission);
        assert_eq!(context.visible_menu_ids, set(&["menu-1", "menu-2"]));
    }

    #[test]
    fn context_visible_grants_fail_closed_when_unknown() {
        let backend = SupplementaryMenuBackend::new([], std::collections::BTreeMap::new());
        let absent = backend.context(&context_headers(None), "acme").unwrap();
        assert!(!absent.has_publish_permission);
        assert_eq!(absent.visible_menu_ids, BTreeSet::new());
        let unknown = backend
            .context(&context_headers(Some("agent.menu.publish")), "acme")
            .unwrap();
        assert!(unknown.has_publish_permission);
        assert_eq!(unknown.visible_menu_ids, BTreeSet::new());
    }

    #[test]
    fn visible_grants_skip_malformed_ids() {
        let permissions = parse_permissions(Some(
            "agent.menu.visible:,agent.menu.visible:has space,agent.menu.visible:ok-1".to_owned(),
        ));
        assert_eq!(visible_grants(&permissions), set(&["ok-1"]));
        let long = format!("agent.menu.visible:{}", "x".repeat(181));
        assert_eq!(
            visible_grants(&parse_permissions(Some(long))),
            BTreeSet::new()
        );
    }

    #[test]
    fn visible_grants_oversize_fails_closed() {
        let permissions: BTreeSet<String> = (0..513)
            .map(|index| format!("agent.menu.visible:menu-{index}"))
            .collect();
        assert_eq!(visible_grants(&permissions), BTreeSet::new());
        let at_limit: BTreeSet<String> = (0..512)
            .map(|index| format!("agent.menu.visible:menu-{index}"))
            .collect();
        assert_eq!(visible_grants(&at_limit).len(), 512);
    }

    #[test]
    fn visible_grants_keeps_wildcard_only_stamp() {
        let permissions =
            parse_permissions(Some("agent.menu.visible:*,agent.menu.publish".to_owned()));
        assert_eq!(visible_grants(&permissions), set(&["*"]));
    }

    #[test]
    fn wildcard_stamp_admits_concrete_menu_without_readable_fields() {
        let mut restricted = definition();
        for field in &mut restricted.fields {
            field.read_audience = vec!["managers".to_owned()];
        }
        let granted = redact_published(
            restricted.clone(),
            "menu-1",
            "co-1",
            &set(&["auditors"]),
            &set(&["*"]),
            false,
        )
        .unwrap();
        assert!(granted.fields.is_empty());
        assert!(
            redact_published(
                restricted.clone(),
                "menu-1",
                "co-1",
                &set(&["auditors"]),
                &BTreeSet::new(),
                false,
            )
            .is_none()
        );
        let base = MenuPublishContext {
            visible_menu_ids: set(&["*"]),
            ..list_context()
        };
        let read = read_context(
            &base,
            &BTreeSet::new(),
            &set(&["auditors"]),
            Some(&restricted),
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(read.visible_menu_ids, set(&["*", "menu-1"]));
        assert_eq!(read.read_authorized_fields, BTreeSet::new());
        let closed = read_context(
            &list_context(),
            &BTreeSet::new(),
            &set(&["auditors"]),
            Some(&restricted),
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(closed.visible_menu_ids, BTreeSet::new());
    }

    #[tokio::test]
    async fn collect_published_page_admits_restricted_menus_for_wildcard_holder() {
        let mut fake = ListFake {
            published: vec![
                named_definition("menu-a-locked", "Locked A", true),
                named_definition("menu-b-locked", "Locked B", true),
            ],
        };
        let mut context = list_context();
        context.visible_menu_ids = set(&["*"]);
        let page = collect_published_page(&mut fake, &context, &set(&["auditors"]), None, false)
            .await
            .unwrap();
        let ids: Vec<&str> = page.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["menu-a-locked", "menu-b-locked"]);
        let closed =
            collect_published_page(&mut fake, &list_context(), &set(&["auditors"]), None, false)
            .await
            .unwrap();
        assert!(closed.items.is_empty());
    }

    #[tokio::test]
    async fn list_and_direct_link_deny_rolled_back_menu_for_latest_role() {
        let mut rolled_back = named_definition("menu-1", "Rolled back", true);
        rolled_back.state = MenuDefinitionState::Disabled;
        let mut draft = named_definition("menu-3", "Draft", true);
        draft.state = MenuDefinitionState::Draft;
        let live = named_definition("menu-2", "Live", true);
        let mut fake = ListFake {
            published: vec![rolled_back.clone(), live.clone(), draft.clone()],
        };
        let mut context = list_context();
        context.visible_menu_ids = set(&["*"]);
        let roles = set(&["managers"]);
        let page = collect_published_page(&mut fake, &context, &roles, None, false)
            .await
            .unwrap();
        let ids: Vec<&str> = page.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["menu-2"]);
        assert!(
            redact_published(rolled_back, "menu-1", "co-1", &roles, &set(&["*"]), false)
                .is_none()
        );
        assert!(
            redact_published(draft, "menu-3", "co-1", &roles, &set(&["*"]), false).is_none()
        );
        assert!(
            redact_published(live, "menu-2", "co-1", &roles, &set(&["*"]), false).is_some()
        );
    }

    #[test]
    fn read_context_derives_visible_records_and_money_from_permissions() {
        let base = list_context();
        let mut definition = definition();
        definition.fields[1].read_audience = vec!["auditors".to_owned()];
        definition.fields[1].export_audience = vec!["directors".to_owned()];
        let permissions = parse_permissions(Some(
            "agent.menu.records.read_all,agent.menu.money.read".to_owned(),
        ));
        let read = read_context(
            &base,
            &permissions,
            &set(&["auditors"]),
            Some(&definition),
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(read.visible_menu_ids, set(&["menu-1"]));
        assert_eq!(
            read.read_authorized_fields,
            set(&["audit", "hours", "note"])
        );
        assert_eq!(read.export_authorized_fields, BTreeSet::new());
        assert!(read.read_all_records);
        assert!(read.money_read);
        assert!(!read.money_export);
        let export = read_context(
            &base,
            &permissions,
            &set(&["directors"]),
            Some(&definition),
            "menu-1",
            true,
            None,
            None,
        );
        assert_eq!(export.export_authorized_fields, set(&["hours", "note"]));
        assert_eq!(export.read_authorized_fields, BTreeSet::new());
    }

    #[test]
    fn read_context_fails_closed_without_definition_or_audience() {
        let base = list_context();
        let permissions = BTreeSet::new();
        let missing = read_context(
            &base,
            &permissions,
            &set(&["managers"]),
            None,
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(missing.visible_menu_ids, BTreeSet::new());
        assert_eq!(missing.read_authorized_fields, BTreeSet::new());
        assert!(!missing.read_all_records);
        assert!(!missing.money_read);
        assert!(!missing.money_export);
        let mut restricted = definition();
        for field in &mut restricted.fields {
            field.audience = vec!["managers".to_owned()];
            field.read_audience = vec!["managers".to_owned()];
            field.export_audience = vec!["managers".to_owned()];
        }
        let denied = read_context(
            &base,
            &permissions,
            &set(&["auditors"]),
            Some(&restricted),
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(denied.visible_menu_ids, BTreeSet::new());
        assert_eq!(denied.read_authorized_fields, BTreeSet::new());
        let granted_base = MenuPublishContext {
            visible_menu_ids: set(&["menu-1"]),
            ..list_context()
        };
        let granted = read_context(
            &granted_base,
            &permissions,
            &set(&["auditors"]),
            Some(&restricted),
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(granted.visible_menu_ids, set(&["menu-1"]));
        assert_eq!(granted.read_authorized_fields, BTreeSet::new());
    }

    #[test]
    fn pre_c7_restricted_write_derives_restricted_read() {
        let base = list_context();
        let permissions = BTreeSet::new();
        let outsider = read_context(
            &base,
            &permissions,
            &set(&["outsiders"]),
            Some(&definition()),
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(outsider.read_authorized_fields, set(&["note"]));
        let outsider_export = read_context(
            &base,
            &permissions,
            &set(&["outsiders"]),
            Some(&definition()),
            "menu-1",
            true,
            None,
            None,
        );
        assert_eq!(outsider_export.export_authorized_fields, set(&["note"]));
        let manager = read_context(
            &base,
            &permissions,
            &set(&["managers"]),
            Some(&definition()),
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(manager.read_authorized_fields, set(&["hours", "note"]));
        let manager_export = read_context(
            &base,
            &permissions,
            &set(&["managers"]),
            Some(&definition()),
            "menu-1",
            true,
            None,
            None,
        );
        assert_eq!(
            manager_export.export_authorized_fields,
            set(&["hours", "note"])
        );
        let mut locked = definition();
        for field in &mut locked.fields {
            field.audience = vec!["managers".to_owned()];
        }
        assert!(
            redact_published(
                locked,
                "menu-1",
                "co-1",
                &set(&["auditors"]),
                &BTreeSet::new(),
                false
            )
            .is_none()
        );
    }

    #[test]
    fn submission_and_read_contexts_thread_workspace_placement_from_headers() {
        let backend = SupplementaryMenuBackend::new([], std::collections::BTreeMap::new());
        let mut headers = context_headers(None);
        headers.insert(
            HeaderName::from_static("x-erpx-workspace-branch"),
            HeaderValue::from_static("branch-1"),
        );
        headers.insert(
            HeaderName::from_static("x-erpx-workspace-department"),
            HeaderValue::from_static("department-1"),
        );
        let submitted = backend.submission_context(&headers, "acme").unwrap();
        assert_eq!(submitted.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(submitted.department_id.as_deref(), Some("department-1"));
        assert_eq!(
            placements(&headers),
            (Some("branch-1".to_owned()), Some("department-1".to_owned()))
        );
        let read = read_context(
            &list_context(),
            &BTreeSet::new(),
            &BTreeSet::new(),
            None,
            "menu-1",
            false,
            submitted.branch_id.as_deref(),
            submitted.department_id.as_deref(),
        );
        assert_eq!(read.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(read.department_id.as_deref(), Some("department-1"));
        let export = read_context(
            &list_context(),
            &BTreeSet::new(),
            &BTreeSet::new(),
            None,
            "menu-1",
            true,
            submitted.branch_id.as_deref(),
            submitted.department_id.as_deref(),
        );
        assert_eq!(export.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(export.department_id.as_deref(), Some("department-1"));
    }

    #[test]
    fn placement_absent_malformed_or_duplicate_is_none() {
        let backend = SupplementaryMenuBackend::new([], std::collections::BTreeMap::new());
        let absent = backend
            .submission_context(&context_headers(None), "acme")
            .unwrap();
        assert_eq!(absent.branch_id, None);
        assert_eq!(absent.department_id, None);
        let mut malformed = context_headers(None);
        malformed.insert(
            HeaderName::from_static("x-erpx-workspace-branch"),
            HeaderValue::from_str("Bad Branch!").unwrap(),
        );
        malformed.insert(
            HeaderName::from_static("x-erpx-workspace-department"),
            HeaderValue::from_static("DEPT-1"),
        );
        let denied = backend.submission_context(&malformed, "acme").unwrap();
        assert_eq!(denied.branch_id, None);
        assert_eq!(denied.department_id, None);
        let mut oversize = context_headers(None);
        oversize.insert(
            HeaderName::from_static("x-erpx-workspace-branch"),
            HeaderValue::from_str(&"b".repeat(129)).unwrap(),
        );
        oversize.insert(
            HeaderName::from_static("x-erpx-workspace-department"),
            HeaderValue::from_static(""),
        );
        assert_eq!(placements(&oversize), (None, None));
        let mut duplicate = context_headers(None);
        duplicate.append(
            HeaderName::from_static("x-erpx-workspace-branch"),
            HeaderValue::from_static("branch-1"),
        );
        duplicate.append(
            HeaderName::from_static("x-erpx-workspace-branch"),
            HeaderValue::from_static("branch-1"),
        );
        assert_eq!(placements(&duplicate), (None, None));
        let mut branch_only = context_headers(None);
        branch_only.insert(
            HeaderName::from_static("x-erpx-workspace-branch"),
            HeaderValue::from_static("branch-1"),
        );
        assert_eq!(
            placements(&branch_only),
            (Some("branch-1".to_owned()), None)
        );
    }

    struct ImpactFake {
        published: Vec<MenuDefinition>,
        stored: Vec<StoredMenuSubmission>,
    }

    impl SupplementaryMenuPorts for ImpactFake {
        type Error = erpx_platform_shared_server::public::BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, Self::Error> {
            Ok(self
                .published
                .iter()
                .find(|value| value.id == menu_id && value.company_id == company_id)
                .cloned())
        }

        async fn pending_review(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, Self::Error> {
            Ok(None)
        }

        async fn save_pending_review(
            &mut self,
            _draft: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        async fn save_published(
            &mut self,
            _definition: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        async fn save_draft(&mut self, _draft: &MenuDraftRecord) -> Result<(), Self::Error> {
            Ok(())
        }

        async fn load_draft(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, Self::Error> {
            Ok(None)
        }

        async fn stored_submissions(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
            version: i64,
            limit: usize,
        ) -> Result<Vec<StoredMenuSubmission>, Self::Error> {
            let mut rows: Vec<StoredMenuSubmission> = self
                .stored
                .iter()
                .filter(|row| row.version == version)
                .cloned()
                .collect();
            rows.truncate(limit);
            Ok(rows)
        }
    }

    fn preview_context() -> MenuPublishContext {
        MenuPublishContext {
            actor_id: Some("editor-1".to_owned()),
            company_id: "co-1".to_owned(),
            has_publish_permission: true,
            money_write: false,
            visible_menu_ids: BTreeSet::new(),
            approved_extension_fields: set(&["menu.note", "menu.hours", "menu.audit"]),
            approver_roles: BTreeSet::new(),
            organization_approver: false,
            author_id: None,
        }
    }

    fn preview_document(state: MenuDefinitionState) -> erpx_agent_server::public::workspace_revision::WorkspaceDocument {
        use erpx_agent_server::public::workspace_revision::{
            DocumentNode, NodePropValue, PageDocument, WorkspaceDocument,
        };
        use std::collections::BTreeMap;
        let node = DocumentNode {
            id: "node-note".to_owned(),
            component: "menu_field_value".to_owned(),
            field: Some("note".to_owned()),
            label: Some("Note".to_owned()),
            text: None,
            props: BTreeMap::from([
                (
                    "field".to_owned(),
                    NodePropValue::Text("note".to_owned()),
                ),
                (
                    "label".to_owned(),
                    NodePropValue::Text("Note".to_owned()),
                ),
                (
                    "show_empty".to_owned(),
                    NodePropValue::Boolean(false),
                ),
            ]),
            children: Vec::new(),
        };
        WorkspaceDocument {
            id: "workspace-1".to_owned(),
            company_id: "co-1".to_owned(),
            title: "Workspace".to_owned(),
            version: 2,
            state,
            menu_id: "menu-1".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/menu-1".to_owned(),
                children: vec![node],
            }],
        }
    }

    #[test]
    fn preview_field_access_follows_read_audience_and_money() {
        let access = preview_field_access(&definition(), &set(&["managers"]), false);
        let names: BTreeSet<String> = access.keys().cloned().collect();
        assert_eq!(names, set(&["note", "hours"]));
        assert!(access.values().all(|grant| !grant.locked && grant.readable));
    }

    #[tokio::test]
    async fn workspace_preview_run_serves_synthetic_only_from_persisted_draft() {
        let mut fake = ImpactFake {
            published: vec![definition()],
            stored: vec![stored(1, "note")],
        };
        let permissions = set(&["agent.menu.publish"]);
        let roles = set(&["managers"]);
        let found = run_workspace_preview(
            &mut fake,
            &preview_context(),
            &permissions,
            &roles,
            "menu-1",
            Some(preview_document(MenuDefinitionState::Draft)),
        )
        .await
        .unwrap();
        let view = found.unwrap();
        assert_eq!(view.id, "workspace-1");
        assert_eq!(view.version, 2);
        let wire = serde_json::to_string(&view).unwrap();
        assert!(wire.contains("synthetic note 1"), "{wire}");
        assert!(!wire.contains("\"done\""), "{wire}");
        let mut denied = preview_context();
        denied.has_publish_permission = false;
        let found = run_workspace_preview(
            &mut fake,
            &denied,
            &permissions,
            &roles,
            "menu-1",
            Some(preview_document(MenuDefinitionState::Draft)),
        )
        .await
        .unwrap();
        assert!(found.is_none());
        let found = run_workspace_preview(
            &mut fake,
            &preview_context(),
            &permissions,
            &roles,
            "menu-1",
            Some(preview_document(MenuDefinitionState::Published)),
        )
        .await
        .unwrap();
        assert!(found.is_none());
        let mut anonymous = preview_context();
        anonymous.actor_id = None;
        let error = run_workspace_preview(
            &mut fake,
            &anonymous,
            &permissions,
            &roles,
            "menu-1",
            Some(preview_document(MenuDefinitionState::Draft)),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_UNAUTHENTICATED");
    }

    fn impact_backend() -> SupplementaryMenuBackend {
        use std::collections::BTreeMap;
        SupplementaryMenuBackend::new(
            [],
            BTreeMap::from([(
                ("acme".to_owned(), "co-1".to_owned()),
                set(&["menu.note", "menu.hours", "menu.audit", "menu.amount"]),
            )]),
        )
    }

    fn impact_headers(permissions: &str) -> HeaderMap {
        let mut headers = context_headers(Some(permissions));
        headers.insert(
            HeaderName::from_static("x-erpx-context-roles"),
            HeaderValue::from_static("managers"),
        );
        headers
    }

    fn stored(id: i64, field: &str) -> StoredMenuSubmission {
        StoredMenuSubmission {
            id,
            version: 1,
            actor_id: "u-1".to_owned(),
            branch_id: None,
            department_id: None,
            values: std::collections::BTreeMap::from([(
                field.to_owned(),
                serde_json::json!("done"),
            )]),
        }
    }

    fn narrowed_draft() -> serde_json::Value {
        serde_json::json!({
            "id": "menu-1",
            "companyId": "co-1",
            "title": "Menu",
            "version": 2,
            "state": "draft",
            "storage": {"collection": "menu_items"},
            "fields": [
                {"name": "note", "label": "note", "kind": "text", "required": false,
                 "audience": ["managers"], "extensionField": "menu.note"},
                {"name": "hours", "label": "hours", "kind": "text", "required": false,
                 "audience": ["managers"], "extensionField": "menu.hours"},
                {"name": "audit", "label": "audit", "kind": "text", "required": false,
                 "audience": ["auditors"], "extensionField": "menu.audit"}
            ]
        })
    }

    #[tokio::test]
    async fn permission_impact_delegation_computes_from_headers_context() {
        let backend = impact_backend();
        let context = backend
            .context(
                &impact_headers("agent.menu.publish,agent.menu.visible:menu-1"),
                "acme",
            )
            .unwrap();
        let mut fake = ImpactFake {
            published: vec![definition()],
            stored: vec![stored(1, "note"), stored(2, "hours")],
        };
        let input = MenuPermissionImpactHttpInput {
            definition: narrowed_draft(),
        };
        let impact = run_permission_impact(&mut fake, &context, "menu-1", &input)
            .await
            .unwrap();
        assert_eq!(impact.menu_id, "menu-1");
        assert_eq!(impact.company_id, "co-1");
        assert_eq!(impact.assessment.published_version, 1);
        assert_eq!(impact.assessment.draft_version, 2);
        assert_eq!(impact.affected_fields.len(), 1);
        assert_eq!(impact.affected_fields[0].name, "note");
        assert_eq!(impact.affected_fields[0].write_lost, vec!["*".to_owned()]);
        assert!(impact.denied_by_change.iter().any(|change| {
            change.field == "note"
                && change.action.as_str() == "write"
                && change.tags == vec!["*".to_owned()]
        }));
        assert!(impact.gained_by_change.iter().any(|change| {
            change.field == "note"
                && change.action.as_str() == "write"
                && change.tags == vec!["managers".to_owned()]
        }));
        assert_eq!(impact.records_examined, 2);
        assert_eq!(impact.affected_records, 1);
        assert_eq!(fake.published[0].version, 1);
    }

    #[tokio::test]
    async fn permission_impact_delegation_preserves_visibility_and_money_gates() {
        let backend = impact_backend();
        let hidden = backend
            .context(&impact_headers("agent.menu.publish"), "acme")
            .unwrap();
        let mut fake = ImpactFake {
            published: vec![definition()],
            stored: vec![stored(1, "note")],
        };
        let input = MenuPermissionImpactHttpInput {
            definition: narrowed_draft(),
        };
        let error = run_permission_impact(&mut fake, &hidden, "menu-1", &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_NOT_VISIBLE");
        let mismatched = run_permission_impact(&mut fake, &hidden, "menu-2", &input)
            .await
            .unwrap_err();
        assert_eq!(mismatched.code, "MENU_PERMISSION_IMPACT_INVALID_TARGET");
        let mut money_draft = narrowed_draft();
        money_draft["fields"].as_array_mut().unwrap().push(
            serde_json::json!({"name": "amount", "label": "amount", "kind": "money",
             "required": false, "audience": ["managers"], "extensionField": "menu.amount"}),
        );
        let money_input = MenuPermissionImpactHttpInput {
            definition: money_draft,
        };
        let visible = backend
            .context(
                &impact_headers("agent.menu.publish,agent.menu.visible:menu-1"),
                "acme",
            )
            .unwrap();
        let denied = run_permission_impact(&mut fake, &visible, "menu-1", &money_input)
            .await
            .unwrap_err();
        assert_eq!(denied.code, "MENU_PUBLISH_MONEY_WRITE_DENIED");
        let allowed = backend
            .context(
                &impact_headers(
                    "agent.menu.publish,agent.menu.visible:menu-1,agent.menu.money.write",
                ),
                "acme",
            )
            .unwrap();
        let impact = run_permission_impact(&mut fake, &allowed, "menu-1", &money_input)
            .await
            .unwrap();
        assert!(
            impact
                .affected_fields
                .iter()
                .any(|field| { field.name == "amount" && field.sensitive && field.added })
        );
    }

    #[tokio::test]
    async fn permission_impact_denies_newly_unpublished_current() {
        let backend = impact_backend();
        let context = backend
            .context(
                &impact_headers("agent.menu.publish,agent.menu.visible:menu-1"),
                "acme",
            )
            .unwrap();
        let mut unpublished = definition();
        unpublished.state = MenuDefinitionState::Disabled;
        let mut fake = ImpactFake {
            published: vec![unpublished],
            stored: vec![stored(1, "note")],
        };
        let input = MenuPermissionImpactHttpInput {
            definition: narrowed_draft(),
        };
        let error = run_permission_impact(&mut fake, &context, "menu-1", &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_PERMISSION_IMPACT_NO_PUBLISHED_VERSION");
        assert_eq!(
            error.kind,
            erpx_platform_shared_server::public::FailureKind::NotFound
        );
    }

    fn workspace_document(
        field_name: &str,
    ) -> erpx_agent_server::public::workspace_revision::WorkspaceDocument {
        use erpx_agent_server::public::workspace_revision::{
            DocumentNode, NodePropValue, PageDocument, WorkspaceDocument,
        };
        use std::collections::BTreeMap;
        let mut node = DocumentNode {
            id: "node-value".to_owned(),
            component: "menu_field_value".to_owned(),
            field: Some(field_name.to_owned()),
            label: Some(field_name.to_owned()),
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        };
        node.props
            .insert("field".to_owned(), NodePropValue::Text(field_name.to_owned()));
        node.props
            .insert("label".to_owned(), NodePropValue::Text(field_name.to_owned()));
        node.props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        WorkspaceDocument {
            id: "workspace-1".to_owned(),
            company_id: "co-1".to_owned(),
            title: "Workspace".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            menu_id: "menu-1".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/menu-1".to_owned(),
                children: vec![node],
            }],
        }
    }

    #[tokio::test]
    async fn published_workspace_projects_own_record_on_current_page() {
        let backend = impact_backend();
        let context = backend
            .context(
                &context_headers(Some("agent.menu.visible:menu-1")),
                "acme",
            )
            .unwrap();
        let mut fake = ImpactFake {
            published: vec![definition()],
            stored: vec![stored(1, "note"), stored(2, "note")],
        };
        let workspace = run_published_workspace(
            &mut fake,
            &context,
            &BTreeSet::new(),
            &BTreeSet::new(),
            "menu-1",
            Some(workspace_document("note")),
            None,
            None,
        )
        .await
        .unwrap()
        .expect("workspace");
        assert_eq!(workspace.menu_version, 1);
        assert_eq!(workspace.page_id, "page-main");
        assert_eq!(workspace.document.pages.len(), 1);
        assert_eq!(workspace.document.pages[0].id, "page-main");
    }

    #[tokio::test]
    async fn published_workspace_falls_back_to_first_surviving_page_without_restricted_leak() {
        use erpx_agent_server::public::workspace_revision::{
            DocumentNode, NodePropValue, PageDocument,
        };
        use std::collections::BTreeMap;
        let backend = impact_backend();
        let context = backend
            .context(
                &context_headers(Some("agent.menu.visible:menu-1")),
                "acme",
            )
            .unwrap();
        let mut hours = DocumentNode {
            id: "node-hours".to_owned(),
            component: "menu_field_value".to_owned(),
            field: Some("hours".to_owned()),
            label: Some("hours".to_owned()),
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        };
        hours.props
            .insert("field".to_owned(), NodePropValue::Text("hours".to_owned()));
        hours.props
            .insert("label".to_owned(), NodePropValue::Text("hours".to_owned()));
        hours.props.insert(
            "show_empty".to_owned(),
            NodePropValue::Boolean(false),
        );
        let mut document = workspace_document("note");
        document.pages.insert(
            0,
            PageDocument {
                id: "page-restricted".to_owned(),
                title: "Restricted".to_owned(),
                route: "ext/menu-1/restricted".to_owned(),
                children: vec![hours],
            },
        );
        let mut fake = ImpactFake {
            published: vec![definition()],
            stored: vec![stored(1, "note")],
        };
        let staff = run_published_workspace(
            &mut fake,
            &context,
            &BTreeSet::new(),
            &BTreeSet::new(),
            "menu-1",
            Some(document.clone()),
            None,
            None,
        )
        .await
        .unwrap()
        .expect("workspace");
        assert_eq!(staff.page_id, "page-main");
        assert_eq!(staff.document.pages.len(), 1);
        assert_eq!(staff.document.pages[0].id, "page-main");
        let wire = serde_json::to_string(&staff).unwrap();
        assert!(!wire.contains("page-restricted"), "{wire}");
        assert!(!wire.contains("ext/menu-1/restricted"), "{wire}");
        assert!(!wire.contains("Restricted"), "{wire}");
        let managers = run_published_workspace(
            &mut fake,
            &context,
            &BTreeSet::new(),
            &set(&["managers"]),
            "menu-1",
            Some(document),
            None,
            None,
        )
        .await
        .unwrap()
        .expect("workspace");
        assert_eq!(managers.page_id, "page-restricted");
        assert_eq!(managers.document.pages.len(), 2);
        assert_eq!(managers.document.pages[0].id, "page-restricted");
        assert_eq!(managers.document.pages[1].id, "page-main");
    }

    #[tokio::test]
    async fn published_workspace_hides_anonymous_missing_and_redacted() {
        let backend = impact_backend();
        let mut anonymous = backend
            .context(&context_headers(Some("agent.menu.visible:*")), "acme")
            .unwrap();
        anonymous.actor_id = None;
        let mut fake = ImpactFake {
            published: vec![definition()],
            stored: vec![stored(1, "note")],
        };
        let error = run_published_workspace(
            &mut fake,
            &anonymous,
            &BTreeSet::new(),
            &BTreeSet::new(),
            "menu-1",
            Some(workspace_document("note")),
            None,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_UNAUTHENTICATED");
        let context = backend
            .context(
                &context_headers(Some("agent.menu.visible:menu-1")),
                "acme",
            )
            .unwrap();
        assert!(
            run_published_workspace(
                &mut fake,
                &context,
                &BTreeSet::new(),
                &BTreeSet::new(),
                "menu-1",
                None,
                None,
                None,
            )
            .await
            .unwrap()
            .is_none()
        );
        let mut fake = ImpactFake {
            published: vec![definition()],
            stored: vec![stored(1, "hours")],
        };
        assert!(
            run_published_workspace(
                &mut fake,
                &context,
                &BTreeSet::new(),
                &BTreeSet::new(),
                "menu-1",
                Some(workspace_document("hours")),
                None,
                None,
            )
            .await
            .unwrap()
            .is_none()
        );
    }

    #[tokio::test]
    async fn published_workspace_hides_rolled_back_menu_for_stale_grant_and_role() {
        let backend = impact_backend();
        let context = backend
            .context(&context_headers(Some("agent.menu.visible:*")), "acme")
            .unwrap();
        for state in [MenuDefinitionState::Disabled, MenuDefinitionState::Draft] {
            let mut rolled_back = definition();
            rolled_back.state = state;
            let mut fake = ImpactFake {
                published: vec![rolled_back],
                stored: vec![stored(1, "note")],
            };
            assert!(
                run_published_workspace(
                    &mut fake,
                    &context,
                    &BTreeSet::new(),
                    &set(&["managers"]),
                    "menu-1",
                    Some(workspace_document("note")),
                    None,
                    None,
                )
                .await
                .unwrap()
                .is_none(),
                "{state:?}"
            );
        }
    }

    struct NoLookupFake;

    impl SupplementaryMenuPorts for NoLookupFake {
        type Error = erpx_platform_shared_server::public::BusinessError;

        async fn published(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDefinition>, Self::Error> {
            Err(erpx_platform_shared_server::public::BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "LOOKUP_BEFORE_AUTH",
                "Definition lookup ran before authentication.",
            ))
        }

        async fn pending_review(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, Self::Error> {
            Ok(None)
        }

        async fn save_pending_review(
            &mut self,
            _draft: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        async fn save_published(
            &mut self,
            _definition: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        async fn save_draft(&mut self, _draft: &MenuDraftRecord) -> Result<(), Self::Error> {
            Ok(())
        }

        async fn load_draft(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, Self::Error> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn published_workspace_authenticates_before_definition_lookup() {
        let backend = impact_backend();
        let mut anonymous = backend
            .context(&context_headers(Some("agent.menu.visible:*")), "acme")
            .unwrap();
        anonymous.actor_id = None;
        let mut fake = NoLookupFake;
        let error = run_published_workspace(
            &mut fake,
            &anonymous,
            &BTreeSet::new(),
            &BTreeSet::new(),
            "menu-1",
            Some(workspace_document("note")),
            None,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_UNAUTHENTICATED");
        let mut blank_company = backend
            .context(&context_headers(Some("agent.menu.visible:*")), "acme")
            .unwrap();
        blank_company.company_id = String::new();
        let error = run_published_workspace(
            &mut fake,
            &blank_company,
            &BTreeSet::new(),
            &BTreeSet::new(),
            "menu-1",
            Some(workspace_document("note")),
            None,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_UNAUTHENTICATED");
        let authenticated = backend
            .context(
                &context_headers(Some("agent.menu.visible:menu-1")),
                "acme",
            )
            .unwrap();
        let error = run_published_workspace(
            &mut fake,
            &authenticated,
            &BTreeSet::new(),
            &BTreeSet::new(),
            "menu-1",
            Some(workspace_document("note")),
            None,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LOOKUP_BEFORE_AUTH");
    }

    #[test]
    fn permitted_fields_follow_write_audience_not_read_audience() {
        let mut value = definition();
        value.fields[1].read_audience = vec!["auditors".to_owned()];
        value.fields[2].audience = Vec::new();
        value.fields[2].read_audience = vec!["managers".to_owned()];
        assert_eq!(
            permitted_fields(&value, &set(&["managers"])),
            set(&["audit", "hours", "note"])
        );
        assert_eq!(
            permitted_fields(&value, &set(&["auditors"])),
            set(&["audit", "note"])
        );
        assert_eq!(
            permitted_fields(&value, &BTreeSet::new()),
            set(&["audit", "note"])
        );
    }

    #[test]
    fn derive_write_authorized_fails_closed_for_unqualified_definitions() {
        use std::collections::BTreeMap;
        let backend = SupplementaryMenuBackend::new(
            [],
            BTreeMap::from([(
                ("acme".to_owned(), "co-1".to_owned()),
                set(&["menu.note", "menu.hours", "menu.audit"]),
            )]),
        );
        let mut manager_headers = context_headers(None);
        manager_headers.insert(
            HeaderName::from_static("x-erpx-context-roles"),
            HeaderValue::from_static("managers"),
        );
        let mut context = backend
            .submission_context(&manager_headers, "acme")
            .unwrap();
        derive_write_authorized(&mut context, Some(&definition()), "menu-1").unwrap();
        assert_eq!(context.authorized_fields, set(&["hours", "note"]));
        let mut disabled = definition();
        disabled.state = MenuDefinitionState::Disabled;
        let mut context = backend
            .submission_context(&manager_headers, "acme")
            .unwrap();
        derive_write_authorized(&mut context, Some(&disabled), "menu-1").unwrap();
        assert_eq!(context.authorized_fields, BTreeSet::new());
        let mut draft = definition();
        draft.state = MenuDefinitionState::Draft;
        let mut context = backend
            .submission_context(&manager_headers, "acme")
            .unwrap();
        derive_write_authorized(&mut context, Some(&draft), "menu-1").unwrap();
        assert_eq!(context.authorized_fields, BTreeSet::new());
        let mut foreign = definition();
        foreign.company_id = "co-2".to_owned();
        let mut context = backend
            .submission_context(&manager_headers, "acme")
            .unwrap();
        derive_write_authorized(&mut context, Some(&foreign), "menu-1").unwrap();
        assert_eq!(context.authorized_fields, BTreeSet::new());
        let mut context = backend
            .submission_context(&manager_headers, "acme")
            .unwrap();
        derive_write_authorized(&mut context, Some(&definition()), "menu-2").unwrap();
        assert_eq!(context.authorized_fields, BTreeSet::new());
        let mut context = backend
            .submission_context(&manager_headers, "acme")
            .unwrap();
        derive_write_authorized(&mut context, None, "menu-1").unwrap();
        assert_eq!(context.authorized_fields, BTreeSet::new());
        let mut anonymous_headers = HeaderMap::new();
        anonymous_headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("co-1"),
        );
        anonymous_headers.insert(
            HeaderName::from_static("x-erpx-context-roles"),
            HeaderValue::from_static("managers"),
        );
        let mut context = backend
            .submission_context(&anonymous_headers, "acme")
            .unwrap();
        derive_write_authorized(&mut context, Some(&definition()), "menu-1").unwrap();
        assert_eq!(context.authorized_fields, BTreeSet::new());
        let mut restricted = definition();
        for field in &mut restricted.fields {
            field.audience = vec!["managers".to_owned()];
        }
        let mut auditor_headers = context_headers(None);
        auditor_headers.insert(
            HeaderName::from_static("x-erpx-context-roles"),
            HeaderValue::from_static("auditors"),
        );
        let mut context = backend
            .submission_context(&auditor_headers, "acme")
            .unwrap();
        let error = derive_write_authorized(&mut context, Some(&restricted), "menu-1").unwrap_err();
        assert_eq!(error.code, "MENU_SUBMISSION_FIELD_NOT_PERMITTED");
        assert_eq!(context.authorized_fields, BTreeSet::new());
        let unapproved_backend = SupplementaryMenuBackend::new([], BTreeMap::new());
        let mut context = unapproved_backend
            .submission_context(&manager_headers, "acme")
            .unwrap();
        let error =
            derive_write_authorized(&mut context, Some(&definition()), "menu-1").unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
    }

    #[test]
    fn read_context_fails_closed_for_unqualified_definitions() {
        let permissions = BTreeSet::new();
        assert!(definition_qualifies(
            Some("u-1"),
            "co-1",
            Some(&definition()),
            "menu-1"
        ));
        assert!(!definition_qualifies(
            Some("u-1"),
            "",
            Some(&definition()),
            "menu-1"
        ));
        let granted = MenuPublishContext {
            visible_menu_ids: set(&["*"]),
            ..list_context()
        };
        let mut disabled = definition();
        disabled.state = MenuDefinitionState::Disabled;
        let read = read_context(
            &granted,
            &permissions,
            &set(&["managers"]),
            Some(&disabled),
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(read.visible_menu_ids, BTreeSet::new());
        assert_eq!(read.read_authorized_fields, BTreeSet::new());
        let export = read_context(
            &granted,
            &permissions,
            &set(&["managers"]),
            Some(&disabled),
            "menu-1",
            true,
            None,
            None,
        );
        assert_eq!(export.visible_menu_ids, BTreeSet::new());
        assert_eq!(export.export_authorized_fields, BTreeSet::new());
        let mut draft = definition();
        draft.state = MenuDefinitionState::Draft;
        let draft_read = read_context(
            &granted,
            &permissions,
            &set(&["managers"]),
            Some(&draft),
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(draft_read.visible_menu_ids, BTreeSet::new());
        assert_eq!(draft_read.read_authorized_fields, BTreeSet::new());
        let mut foreign = definition();
        foreign.company_id = "co-2".to_owned();
        let foreign_read = read_context(
            &granted,
            &permissions,
            &set(&["managers"]),
            Some(&foreign),
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(foreign_read.visible_menu_ids, BTreeSet::new());
        assert_eq!(foreign_read.read_authorized_fields, BTreeSet::new());
        let missing = read_context(
            &granted,
            &permissions,
            &set(&["managers"]),
            None,
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(missing.visible_menu_ids, BTreeSet::new());
        assert_eq!(missing.read_authorized_fields, BTreeSet::new());
        let mut anonymous = MenuPublishContext {
            visible_menu_ids: set(&["menu-1"]),
            ..list_context()
        };
        anonymous.actor_id = None;
        let anonymous_read = read_context(
            &anonymous,
            &permissions,
            &set(&["managers"]),
            Some(&definition()),
            "menu-1",
            false,
            None,
            None,
        );
        assert_eq!(anonymous_read.visible_menu_ids, BTreeSet::new());
        assert_eq!(anonymous_read.read_authorized_fields, BTreeSet::new());
    }

    fn stored_record() -> StoredMenuSubmission {
        StoredMenuSubmission {
            id: 7,
            version: 1,
            actor_id: "u-1".to_owned(),
            branch_id: None,
            department_id: None,
            values: std::collections::BTreeMap::from([
                ("note".to_owned(), serde_json::json!("Morning")),
                ("hours".to_owned(), serde_json::json!("8")),
                ("audit".to_owned(), serde_json::json!("secret")),
            ]),
        }
    }

    #[tokio::test]
    async fn submission_reads_filter_real_record_fields_by_role() {
        let mut fake = ImpactFake {
            published: vec![definition()],
            stored: vec![stored_record()],
        };
        let base = list_context();
        let rows = run_submission_read(
            &mut fake,
            &base,
            &BTreeSet::new(),
            &set(&["managers"]),
            "menu-1",
            1,
            false,
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(rows.len(), 1);
        let names: Vec<&str> = rows[0].values.keys().map(String::as_str).collect();
        assert_eq!(names, vec!["hours", "note"]);
        let exported = run_submission_read(
            &mut fake,
            &base,
            &BTreeSet::new(),
            &set(&["managers"]),
            "menu-1",
            1,
            true,
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(exported.len(), 1);
        let names: Vec<&str> = exported[0].values.keys().map(String::as_str).collect();
        assert_eq!(names, vec!["hours", "note"]);
    }

    #[tokio::test]
    async fn submission_read_fails_closed_for_disabled_definition() {
        let mut disabled = definition();
        disabled.state = MenuDefinitionState::Disabled;
        let mut fake = ImpactFake {
            published: vec![disabled],
            stored: vec![stored_record()],
        };
        let mut base = list_context();
        base.visible_menu_ids = set(&["menu-1"]);
        let error = run_submission_read(
            &mut fake,
            &base,
            &BTreeSet::new(),
            &set(&["managers"]),
            "menu-1",
            1,
            false,
            None,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_NOT_VISIBLE");
    }

    #[tokio::test]
    async fn submission_export_fails_closed_for_rolled_back_definition() {
        for state in [MenuDefinitionState::Disabled, MenuDefinitionState::Draft] {
            let mut rolled_back = definition();
            rolled_back.state = state;
            let mut fake = ImpactFake {
                published: vec![rolled_back],
                stored: vec![stored_record()],
            };
            let mut base = list_context();
            base.visible_menu_ids = set(&["menu-1"]);
            let error = run_submission_read(
                &mut fake,
                &base,
                &BTreeSet::new(),
                &set(&["managers"]),
                "menu-1",
                1,
                true,
                None,
                None,
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "MENU_NOT_VISIBLE", "{state:?}");
        }
    }

    #[tokio::test]
    async fn submission_read_rejects_unapproved_definition_fields() {
        let mut fake = ImpactFake {
            published: vec![definition()],
            stored: Vec::new(),
        };
        let mut base = list_context();
        base.approved_extension_fields = BTreeSet::new();
        let error = run_submission_read(
            &mut fake,
            &base,
            &BTreeSet::new(),
            &set(&["managers"]),
            "menu-1",
            1,
            false,
            None,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
    }
}
