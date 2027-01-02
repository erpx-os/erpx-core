use crate::supplementary_menu::application_supplementary_menu::{
    MenuPublishGate, MenuPublishGateReason, MenuPublishInput, MenuPublishOutcome,
    MenuPublishedSummary, MenuSubmissionEditInput, MenuSubmissionInput, MenuSubmissionReadInput,
    SupplementaryMenuPorts, VisibleMenuSubmission, adjust_narrowing, decode_menu_cursor,
    disable_menu_definition, edit_menu_submission, export_menu_submissions, gate_menu_publish,
    gate_menu_publish_routed, parse_menu_definition, preview_permission_impact,
    publish_initial_menu_definition, publish_menu_definition, read_menu_submissions,
    submit_menu_submission, uninstall_menu_definition, validate_menu_definition,
    validate_menu_submission,
};
use crate::supplementary_menu::workspace_projection::{
    ProjectedWorkspaceDocument, PublishedWorkspace, WorkspacePreviewInput,
    WorkspaceProjectionInput, project_published_workspace, project_workspace_preview,
};
use crate::supplementary_menu::menu_impact::{
    MenuHumanDecision, MenuImpactAssessment, MenuImpactReason,
    PermissionImpact, classify_menu_impact,
};
use crate::supplementary_menu::schema_projection::ProjectedSchema;
use crate::supplementary_menu::domain_supplementary_menu::{
    MenuDefinition, MenuDefinitionState, MenuFieldKind, ValidatedMenuSubmission,
};
use crate::workspace::workspace_document::WorkspaceDocument;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 128 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type SupplementaryMenuHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct MenuPublishContext {
    pub actor_id: Option<String>,
    pub company_id: String,
    pub has_publish_permission: bool,
    pub money_write: bool,
    pub visible_menu_ids: BTreeSet<String>,
    pub approved_extension_fields: BTreeSet<String>,
    pub approver_roles: BTreeSet<String>,
    pub organization_approver: bool,
    pub author_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuPublishHttpInput {
    pub draft: Value,
    pub decision: MenuHumanDecision,
    pub version_in_use: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuReviewDecisionHttpInput {
    pub decision: MenuHumanDecision,
    pub version_in_use: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuPermissionImpactHttpInput {
    pub definition: Value,
}

#[derive(Clone, Debug)]
pub struct MenuSubmissionContext {
    pub actor_id: Option<String>,
    pub company_id: String,
    pub approved_extension_fields: BTreeSet<String>,
    pub actor_roles: BTreeSet<String>,
    pub authorized_fields: BTreeSet<String>,
    pub money_write: bool,
    pub write_all_records: bool,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuSubmissionHttpInput {
    pub expected_version: i64,
    pub values: Value,
}

#[derive(Clone, Debug)]
pub struct MenuReadContext {
    pub actor_id: Option<String>,
    pub company_id: String,
    pub visible_menu_ids: BTreeSet<String>,
    pub read_all_records: bool,
    pub approved_extension_fields: BTreeSet<String>,
    pub actor_roles: BTreeSet<String>,
    pub read_authorized_fields: BTreeSet<String>,
    pub export_authorized_fields: BTreeSet<String>,
    pub money_read: bool,
    pub money_export: bool,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

pub struct SupplementaryMenuSubmissionReadHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub menu_id: &'a str,
    pub expected_version: i64,
}

pub struct SupplementaryMenuPublishHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub input: MenuPublishHttpInput,
}

pub struct SupplementaryMenuPendingReviewHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub menu_id: &'a str,
}

pub struct SupplementaryMenuPublishedHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub menu_id: &'a str,
}

pub struct SupplementaryMenuPublishedWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub menu_id: &'a str,
}

pub struct SupplementaryMenuWorkspacePreviewHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub menu_id: &'a str,
    pub version: i64,
}

pub struct SupplementaryMenuAssessmentsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub menu_id: &'a str,
    pub limit: usize,
}

pub struct SupplementaryMenuPublishedListHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub after_id: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuPublishedListPage {
    pub items: Vec<MenuPublishedSummary>,
    pub next_cursor: Option<String>,
}

pub struct SupplementaryMenuReviewDecisionHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub menu_id: &'a str,
    pub key: &'a str,
    pub input: MenuReviewDecisionHttpInput,
}

pub struct SupplementaryMenuLifecycleHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub menu_id: &'a str,
    pub key: &'a str,
}

pub struct SupplementaryMenuPermissionImpactHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub menu_id: &'a str,
    pub key: &'a str,
    pub input: MenuPermissionImpactHttpInput,
}

pub struct SupplementaryMenuSubmissionHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub menu_id: &'a str,
    pub key: &'a str,
    pub input: MenuSubmissionHttpInput,
}

pub struct SupplementaryMenuSubmissionEditHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub menu_id: &'a str,
    pub submission_id: i64,
    pub key: &'a str,
    pub input: MenuSubmissionHttpInput,
}

pub trait SupplementaryMenuHttpBackend: Send + Sync {
    fn publish_initial<'a>(
        &'a self,
        request: SupplementaryMenuPublishHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate>;

    fn publish<'a>(
        &'a self,
        request: SupplementaryMenuPublishHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate>;

    fn pending_review<'a>(
        &'a self,
        request: SupplementaryMenuPendingReviewHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Option<(MenuDefinition, MenuPublishGate)>>;

    fn assessments<'a>(
        &'a self,
        request: SupplementaryMenuAssessmentsHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Vec<MenuPublishGate>> {
        let _ = request;
        Box::pin(async move { Err(unavailable()) })
    }

    fn published<'a>(
        &'a self,
        request: SupplementaryMenuPublishedHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Option<MenuDefinition>> {
        let _ = request;
        Box::pin(async move { Err(unavailable()) })
    }

    fn published_workspace<'a>(
        &'a self,
        request: SupplementaryMenuPublishedWorkspaceHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Option<PublishedWorkspace>> {
        let _ = request;
        Box::pin(async move { Err(unavailable()) })
    }

    fn workspace_preview<'a>(
        &'a self,
        request: SupplementaryMenuWorkspacePreviewHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Option<ProjectedWorkspaceDocument>> {
        let _ = request;
        Box::pin(async move { Err(unavailable()) })
    }

    fn list_published<'a>(
        &'a self,
        request: SupplementaryMenuPublishedListHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishedListPage> {
        let _ = request;
        Box::pin(async move { Err(unavailable()) })
    }

    fn review_decision<'a>(
        &'a self,
        request: SupplementaryMenuReviewDecisionHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate> {
        let _ = request;
        Box::pin(async move { Err(unavailable()) })
    }

    fn permission_impact<'a>(
        &'a self,
        request: SupplementaryMenuPermissionImpactHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, PermissionImpact> {
        let _ = request;
        Box::pin(async move { Err(unavailable()) })
    }

    fn disable<'a>(
        &'a self,
        request: SupplementaryMenuLifecycleHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuDefinition> {
        let _ = request;
        Box::pin(async move { Err(unavailable()) })
    }

    fn uninstall<'a>(
        &'a self,
        request: SupplementaryMenuLifecycleHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, bool> {
        let _ = request;
        Box::pin(async move { Err(unavailable()) })
    }

    fn submit<'a>(
        &'a self,
        request: SupplementaryMenuSubmissionHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, ValidatedMenuSubmission> {
        let _ = request;
        Box::pin(async move { Err(submission_unavailable()) })
    }

    fn edit_submission<'a>(
        &'a self,
        request: SupplementaryMenuSubmissionEditHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, ValidatedMenuSubmission> {
        let _ = request;
        Box::pin(async move { Err(submission_edit_unavailable()) })
    }

    fn list_submissions<'a>(
        &'a self,
        request: SupplementaryMenuSubmissionReadHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Vec<VisibleMenuSubmission>> {
        let _ = request;
        Box::pin(async move { Err(submission_read_unavailable()) })
    }

    fn export_submissions<'a>(
        &'a self,
        request: SupplementaryMenuSubmissionReadHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Vec<VisibleMenuSubmission>> {
        let _ = request;
        Box::pin(async move { Err(submission_read_unavailable()) })
    }
}

pub struct SupplementaryMenuHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn SupplementaryMenuHttpBackend>,
}

struct SupplementaryMenuHttpState {
    targets: BTreeMap<(String, String), SupplementaryMenuHttpTarget>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "SUPPLEMENTARY_MENU_REQUEST_INVALID",
        "Use one bounded supplementary menu request.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "MENU_PUBLISH_UNAUTHENTICATED",
        "Sign in before publishing a supplementary menu.",
    )
}

fn company_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_PUBLISH_COMPANY_MISMATCH",
        "The supplementary menu belongs to another Company scope.",
    )
}

fn permission_impact_invalid_target() -> BusinessError {
    BusinessError::invalid(
        "MENU_PERMISSION_IMPACT_INVALID_TARGET",
        "Preview permission impact for the menu named in the request path only.",
    )
}

fn pending_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENU_PUBLISH_PENDING_NOT_FOUND",
        "No pending supplementary menu review exists for this menu.",
    )
}

fn published_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENU_PUBLISHED_NOT_FOUND",
        "No published supplementary menu exists for this menu.",
    )
}

fn preview_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENU_WORKSPACE_PREVIEW_NOT_FOUND",
        "No supplementary workspace draft preview exists for this menu.",
    )
}

fn menu_not_visible() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENU_NOT_VISIBLE",
        "No visible supplementary menu exists for this menu.",
    )
}

fn menu_visible(visible_menu_ids: &BTreeSet<String>, menu_id: &str) -> bool {
    visible_menu_ids.contains("*") || visible_menu_ids.contains(menu_id)
}

fn initial_denied_error(reason: MenuPublishGateReason) -> BusinessError {
    let (code, message) = match reason {
        MenuPublishGateReason::PublishDenied => (
            "MENU_PUBLISH_INITIAL_DENIED",
            "Initial publication was denied by the human decision.",
        ),
        MenuPublishGateReason::AwaitingDecision => (
            "MENU_PUBLISH_INITIAL_AWAITING_DECISION",
            "Initial publication requires an explicit publish-approved human decision.",
        ),
        MenuPublishGateReason::MissingPermission => (
            "MENU_PUBLISH_INITIAL_MISSING_PERMISSION",
            "Initial publication requires publish permission.",
        ),
        MenuPublishGateReason::MissingActor => (
            "MENU_PUBLISH_INITIAL_MISSING_ACTOR",
            "Initial publication requires a recorded actor.",
        ),
        MenuPublishGateReason::ApprovalRouteNotSatisfied => (
            "MENU_PUBLISH_INITIAL_APPROVAL_ROUTE_NOT_SATISFIED",
            "Initial publication requires the organization approver for this change.",
        ),
        MenuPublishGateReason::SelfApprovalDenied => (
            "MENU_PUBLISH_INITIAL_SELF_APPROVAL_DENIED",
            "Initial publication requires an approver distinct from the draft author.",
        ),
        MenuPublishGateReason::InvalidApprovalRoutes => (
            "MENU_PUBLISH_INITIAL_INVALID_APPROVAL_ROUTES",
            "Initial publication approval routes do not match its impact; review it again.",
        ),
        MenuPublishGateReason::HighImpact => (
            "MENU_PUBLISH_INITIAL_HIGH_IMPACT",
            "Initial publication requires an organization-route approval.",
        ),
        _ => (
            "MENU_PUBLISH_INITIAL_DENIED",
            "Initial publication was denied.",
        ),
    };
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn money_write_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_PUBLISH_MONEY_WRITE_DENIED",
        "Publishing a supplementary menu that adds or changes a money field requires money-write permission.",
    )
}

fn lifecycle_not_permitted() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_LIFECYCLE_NOT_PERMITTED",
        "Disabling or uninstalling a supplementary menu requires publish permission.",
    )
}

fn audit_not_permitted() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_AUDIT_NOT_PERMITTED",
        "Reading supplementary menu publish assessments requires publish permission.",
    )
}

fn submission_money_write_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_SUBMISSION_MONEY_WRITE_DENIED",
        "Submitting a value for a money field requires money-write permission.",
    )
}

fn money_field_names(definition: &MenuDefinition) -> BTreeSet<&str> {
    definition
        .fields
        .iter()
        .filter(|field| field.kind == MenuFieldKind::Money)
        .map(|field| field.name.as_str())
        .collect()
}

fn contains_money_field(values: &Value, money: &BTreeSet<&str>) -> bool {
    let mut stack = vec![values];
    while let Some(value) = stack.pop() {
        match value {
            Value::Object(object) => {
                if object.keys().any(|name| money.contains(name.as_str())) {
                    return true;
                }
                stack.extend(object.values());
            }
            Value::Array(items) => stack.extend(items.iter()),
            _ => {}
        }
    }
    false
}

fn publish_is_money_affecting(published: Option<&MenuDefinition>, draft: &MenuDefinition) -> bool {
    let money = money_field_names(draft);
    let Some(published) = published else {
        return !money.is_empty();
    };
    if classify_menu_impact(published, draft)
        .impact
        .contains(MenuImpactReason::MoneyFieldChanged)
    {
        return true;
    }
    if money != money_field_names(published) {
        return true;
    }
    draft.fields.iter().any(|after| {
        let Some(before) = published
            .fields
            .iter()
            .find(|field| field.name == after.name)
        else {
            return false;
        };
        before != after
            && (before.kind == MenuFieldKind::Money || after.kind == MenuFieldKind::Money)
    })
}

fn no_published_version() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENU_PUBLISH_NO_PUBLISHED_VERSION",
        "Publish a supplementary menu only after a published version exists to classify against.",
    )
}

fn stored_assessment_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MENU_PUBLISH_STORED_ASSESSMENT_MISMATCH",
        "The pending supplementary menu draft no longer matches the review recorded for it; review it again before deciding.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLEMENTARY_MENU_UNAVAILABLE",
        "The native supplementary menu service is unavailable.",
    )
}

fn submission_unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "MENU_SUBMISSION_UNAUTHENTICATED",
        "Sign in before submitting a supplementary menu form.",
    )
}

fn submission_edit_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MENU_SUBMISSION_EDIT_UNAVAILABLE",
        "Supplementary menu form submission edits are unavailable.",
    )
}

fn submission_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MENU_SUBMISSION_PERSISTENCE_UNAVAILABLE",
        "Supplementary menu form submission persistence is unavailable.",
    )
}

fn submission_read_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MENU_SUBMISSION_READ_UNAVAILABLE",
        "Supplementary menu form submission reads are unavailable.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "SUPPLEMENTARY_MENU_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| invalid())?;
    if values.next().is_some() {
        return Err(invalid());
    }
    Ok(first)
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn target<'a>(
    state: &'a SupplementaryMenuHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a SupplementaryMenuHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    match unique_header(headers, ORIGIN_HEADER)? {
        Some(origin) if origin == target.origin => Ok(()),
        _ => Err(forbidden()),
    }
    .map(|()| target)
}

fn parse_publish_input(body: &Value, initial: bool) -> Result<MenuPublishHttpInput, BusinessError> {
    let object = body.as_object().ok_or_else(invalid)?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if !keys.is_subset(&BTreeSet::from(["draft", "decision", "versionInUse"])) {
        return Err(invalid());
    }
    let draft = object
        .get("draft")
        .filter(|value| value.is_object())
        .ok_or_else(invalid)?
        .clone();
    let decision_text = object
        .get("decision")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    let decision: MenuHumanDecision =
        serde_json::from_value(Value::String(decision_text.to_owned())).map_err(|_| invalid())?;
    let version_in_use = match object.get("versionInUse") {
        Some(value) => value.as_i64().ok_or_else(invalid)?,
        None if initial => 0,
        None => return Err(invalid()),
    };
    if version_in_use < 0 {
        return Err(invalid());
    }
    Ok(MenuPublishHttpInput {
        draft,
        decision,
        version_in_use,
    })
}

fn require_actor<P: SupplementaryMenuPorts>(context: &MenuPublishContext) -> Result<(), P::Error> {
    let actor = context
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if actor.is_none() || context.company_id.trim().is_empty() {
        return Err(unauthenticated().into());
    }
    Ok(())
}

fn trusted_pending_author(
    pending: Option<(MenuDefinition, MenuPublishGate)>,
    draft: &MenuDefinition,
    published_version: i64,
) -> Option<String> {
    let (stored, gate) = pending?;
    if stored.id != draft.id
        || stored.company_id != draft.company_id
        || stored.version != draft.version
        || stored.content_hash() != draft.content_hash()
    {
        return None;
    }
    let assessment = &gate.assessment;
    if assessment.menu_id != draft.id
        || assessment.company_id != draft.company_id
        || assessment.draft_version != draft.version
        || assessment.published_version != published_version
        || (!assessment.content_hash.is_empty()
            && assessment.content_hash != draft.content_hash())
    {
        return None;
    }
    gate.actor_id.filter(|actor| !actor.trim().is_empty())
}

fn publish_input(
    context: &MenuPublishContext,
    input: &MenuPublishHttpInput,
    author_id: Option<String>,
) -> MenuPublishInput {
    MenuPublishInput {
        draft: input.draft.clone(),
        approved_extension_fields: context.approved_extension_fields.clone(),
        decision: input.decision,
        actor_id: context.actor_id.clone(),
        has_publish_permission: context.has_publish_permission,
        version_in_use: input.version_in_use,
        approver_roles: context.approver_roles.clone(),
        organization_approver: context.organization_approver,
        author_id,
    }
}

fn pending_author_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MENU_PUBLISH_PENDING_AUTHOR_MISMATCH",
        "The pending supplementary menu was submitted by another actor; its author cannot change while it awaits review.",
    )
}

fn stored_draft_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MENU_PUBLISH_STORED_DRAFT_MISMATCH",
        "Publish only the exact stored pending draft; the submitted draft does not match the version under review.",
    )
}

fn initial_already_published() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MENU_PUBLISH_INITIAL_ALREADY_PUBLISHED",
        "Initial publication applies only when no published version exists; use the diff-path publish for later versions.",
    )
}

fn legacy_pending(
    stored: &MenuDefinition,
    gate: &MenuPublishGate,
    draft: &MenuDefinition,
) -> bool {
    if stored != draft
        || !gate.assessment.content_hash.is_empty()
        || gate.version_in_use != 0
        || !matches!(
            gate.decision,
            MenuHumanDecision::Pending | MenuHumanDecision::SentForReview
        )
    {
        return false;
    }
    let mut assessment = gate.assessment.clone();
    assessment.content_hash = stored.content_hash();
    assessment == MenuImpactAssessment::initial(draft)
}

async fn legacy_initial<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    input: &MenuPublishHttpInput,
    draft: &MenuDefinition,
    stored_gate: &MenuPublishGate,
) -> Result<MenuPublishGate, P::Error> {
    let actor = context
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if ports
        .published(&draft.id, &draft.company_id)
        .await?
        .is_some()
    {
        return Err(initial_already_published().into());
    }
    if input.version_in_use != stored_gate.version_in_use {
        return Err(stored_draft_mismatch().into());
    }
    if matches!(
        input.decision,
        MenuHumanDecision::Pending | MenuHumanDecision::SentForReview
    ) {
        let stored_actor = stored_gate
            .actor_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if stored_actor != actor.as_deref() {
            return Err(pending_author_mismatch().into());
        }
        let assessment = MenuImpactAssessment::initial(draft);
        let record = assessment.clone().decide(input.decision, actor, 0);
        return Ok(gate_menu_publish_routed(
            &assessment,
            &record,
            context.has_publish_permission,
            &context.approver_roles,
            context.organization_approver,
            None,
        ));
    }
    let assessment = MenuImpactAssessment::initial(draft);
    if !context.has_publish_permission {
        let gate = MenuPublishGate {
            assessment,
            decision: input.decision,
            actor_id: actor,
            has_publish_permission: false,
            version_in_use: 0,
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::MissingPermission,
        };
        ports.record_denied_gate(&gate).await?;
        return Ok(gate);
    }
    let Some(actor) = actor else {
        let gate = MenuPublishGate {
            assessment,
            decision: input.decision,
            actor_id: None,
            has_publish_permission: context.has_publish_permission,
            version_in_use: 0,
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::MissingActor,
        };
        ports.record_denied_gate(&gate).await?;
        return Ok(gate);
    };
    let author_id = stored_gate
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let record = assessment
        .clone()
        .decide(MenuHumanDecision::PublishApproved, Some(actor), 0);
    let gate = gate_menu_publish_routed(
        &assessment,
        &record,
        context.has_publish_permission,
        &context.approver_roles,
        context.organization_approver,
        author_id.as_deref(),
    );
    if gate.outcome == MenuPublishOutcome::Allowed {
        let mut definition = draft.clone();
        definition.state = MenuDefinitionState::Published;
        definition.materialize_audiences();
        ports.save_published(&definition, &gate).await?;
    } else {
        ports.record_denied_gate(&gate).await?;
    }
    Ok(gate)
}

pub async fn publish_initial_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    input: &MenuPublishHttpInput,
) -> Result<MenuPublishGate, P::Error> {
    require_actor::<P>(context)?;
    let draft = parse_menu_definition(&input.draft, &context.approved_extension_fields)?;
    if draft.company_id != context.company_id {
        return Err(company_mismatch().into());
    }
    if !context.money_write && publish_is_money_affecting(None, &draft) {
        let gate = MenuPublishGate {
            assessment: MenuImpactAssessment::initial(&draft),
            decision: input.decision,
            actor_id: context.actor_id.clone(),
            has_publish_permission: context.has_publish_permission,
            version_in_use: 0,
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::MoneyWriteDenied,
        };
        ports.record_denied_gate(&gate).await?;
        return Ok(gate);
    }
    let pending = ports.pending_review(&draft.id, &draft.company_id).await?;
    if matches!(
        input.decision,
        MenuHumanDecision::Pending
            | MenuHumanDecision::SentForReview
            | MenuHumanDecision::PublishApproved
    ) {
        if let Some((stored, stored_gate)) = &pending {
            if legacy_pending(stored, stored_gate, &draft) {
                return legacy_initial(ports, context, input, &draft, stored_gate).await;
            }
        }
    }
    let author_id = trusted_pending_author(pending, &draft, 0);
    let gate =
        publish_initial_menu_definition(ports, &publish_input(context, input, author_id)).await?;
    Ok(gate)
}

pub async fn publish_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    input: &MenuPublishHttpInput,
) -> Result<MenuPublishGate, P::Error> {
    require_actor::<P>(context)?;
    let draft = parse_menu_definition(&input.draft, &context.approved_extension_fields)?;
    if draft.company_id != context.company_id {
        return Err(company_mismatch().into());
    }
    if !context.money_write {
        let published = ports.published(&draft.id, &draft.company_id).await?;
        if publish_is_money_affecting(published.as_ref(), &draft) {
            let assessment = match &published {
                Some(published) => {
                    adjust_narrowing(published, &draft, &classify_menu_impact(published, &draft))
                }
                None => MenuImpactAssessment::initial(&draft),
            };
            let gate = MenuPublishGate {
                assessment,
                decision: input.decision,
                actor_id: context.actor_id.clone(),
                has_publish_permission: context.has_publish_permission,
                version_in_use: input.version_in_use,
                outcome: MenuPublishOutcome::Denied,
                reason: MenuPublishGateReason::MoneyWriteDenied,
            };
            ports.record_denied_gate(&gate).await?;
            return Ok(gate);
        }
    }
    let author_id = trusted_pending_author(
        ports.pending_review(&draft.id, &draft.company_id).await?,
        &draft,
        input.version_in_use,
    );
    publish_menu_definition(ports, &publish_input(context, input, author_id)).await
}

pub async fn pending_review_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    menu_id: &str,
) -> Result<Option<(MenuDefinition, MenuPublishGate)>, P::Error> {
    require_actor::<P>(context)?;
    ports.pending_review(menu_id, &context.company_id).await
}

pub async fn list_assessments_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    menu_id: &str,
    limit: usize,
) -> Result<Vec<MenuPublishGate>, P::Error> {
    require_actor::<P>(context)?;
    if !context.has_publish_permission {
        return Err(audit_not_permitted().into());
    }
    if !(1..=100).contains(&limit) || !valid_menu_id(menu_id) {
        return Err(invalid().into());
    }
    ports
        .stored_assessments(&context.company_id, menu_id, limit)
        .await
}

pub async fn permission_impact_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    menu_id: &str,
    draft: &MenuDefinition,
) -> Result<PermissionImpact, P::Error> {
    require_actor::<P>(context)?;
    if draft.id != menu_id {
        return Err(permission_impact_invalid_target().into());
    }
    if draft.company_id != context.company_id {
        return Err(company_mismatch().into());
    }
    if !menu_visible(&context.visible_menu_ids, menu_id) {
        return Err(menu_not_visible().into());
    }
    let published = ports
        .published(menu_id, &context.company_id)
        .await?
        .ok_or_else(|| no_published_version().into())?;
    if published.company_id != context.company_id {
        return Err(menu_not_visible().into());
    }
    if !context.money_write && publish_is_money_affecting(Some(&published), draft) {
        return Err(money_write_denied().into());
    }
    preview_permission_impact(ports, draft).await
}

fn parse_review_decision_input(body: &Value) -> Result<MenuReviewDecisionHttpInput, BusinessError> {
    let object = body.as_object().ok_or_else(invalid)?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if !keys.is_subset(&BTreeSet::from(["decision", "versionInUse"])) {
        return Err(invalid());
    }
    let decision_text = object
        .get("decision")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    let decision: MenuHumanDecision =
        serde_json::from_value(Value::String(decision_text.to_owned())).map_err(|_| invalid())?;
    if !matches!(
        decision,
        MenuHumanDecision::PublishApproved | MenuHumanDecision::PublishDenied
    ) {
        return Err(invalid());
    }
    let version_in_use = object
        .get("versionInUse")
        .and_then(Value::as_i64)
        .ok_or_else(invalid)?;
    if version_in_use < 0 {
        return Err(invalid());
    }
    Ok(MenuReviewDecisionHttpInput {
        decision,
        version_in_use,
    })
}

pub async fn published_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    menu_id: &str,
) -> Result<Option<MenuDefinition>, P::Error> {
    require_actor::<P>(context)?;
    let found = ports.published(menu_id, &context.company_id).await?;
    if let Some(definition) = &found {
        if definition.id != menu_id
            || definition.company_id != context.company_id
            || definition.state != MenuDefinitionState::Published
            || !menu_visible(&context.visible_menu_ids, &definition.id)
        {
            return Ok(None);
        }
        validate_menu_definition(definition, &context.approved_extension_fields)?;
    }
    Ok(found)
}

pub async fn published_workspace_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    menu_id: &str,
    document: &WorkspaceDocument,
    input: &WorkspaceProjectionInput,
    page_id: &str,
) -> Result<Option<PublishedWorkspace>, P::Error> {
    require_actor::<P>(context)?;
    let found = ports.published(menu_id, &context.company_id).await?;
    let Some(definition) = found else {
        return Ok(None);
    };
    if definition.id != menu_id
        || definition.company_id != context.company_id
        || definition.state != MenuDefinitionState::Published
        || !menu_visible(&context.visible_menu_ids, &definition.id)
    {
        return Ok(None);
    }
    validate_menu_definition(&definition, &context.approved_extension_fields)?;
    match project_published_workspace(document, &definition, input, page_id) {
        Ok(workspace) => Ok(Some(workspace)),
        Err(error) if error.code == "WORKSPACE_PROJECTION_NOT_FOUND" => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub async fn workspace_preview_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    menu_id: &str,
    document: &WorkspaceDocument,
    projected: &ProjectedSchema,
    input: &WorkspacePreviewInput,
) -> Result<Option<ProjectedWorkspaceDocument>, P::Error> {
    require_actor::<P>(context)?;
    if !context.has_publish_permission {
        return Ok(None);
    }
    let found = match ports.published(menu_id, &context.company_id).await? {
        Some(definition) => Some(definition),
        None => match ports.pending_review(menu_id, &context.company_id).await? {
            Some((definition, _gate)) => Some(definition),
            None => None,
        },
    };
    let Some(definition) = found else {
        return Ok(None);
    };
    if definition.id != menu_id
        || definition.company_id != context.company_id
        || definition.state == MenuDefinitionState::Disabled
    {
        return Ok(None);
    }
    validate_menu_definition(&definition, &context.approved_extension_fields)?;
    match project_workspace_preview(document, &definition, projected, input) {
        Ok(view) => Ok(Some(view)),
        Err(error) if error.code == "WORKSPACE_PROJECTION_NOT_FOUND" => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub async fn list_published_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    after_id: Option<&str>,
    limit: usize,
) -> Result<Vec<MenuDefinition>, P::Error> {
    require_actor::<P>(context)?;
    if !(1..=100).contains(&limit) || after_id.is_some_and(|id| !valid_menu_id(id)) {
        return Err(invalid().into());
    }
    let definitions = ports
        .list_published(&context.company_id, after_id, limit)
        .await?;
    let mut visible = Vec::with_capacity(definitions.len());
    for definition in definitions {
        if definition.company_id != context.company_id {
            return Err(unavailable().into());
        }
        if definition.state != MenuDefinitionState::Published {
            continue;
        }
        if !menu_visible(&context.visible_menu_ids, &definition.id) {
            continue;
        }
        validate_menu_definition(&definition, &context.approved_extension_fields)?;
        visible.push(definition);
    }
    Ok(visible)
}

fn guard_review_gate(
    gate: MenuPublishGate,
    author_id: Option<&str>,
    stored: &MenuPublishGate,
    caller_id: Option<&str>,
) -> MenuPublishGate {
    let caller = caller_id
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let stored_approver = match stored.decision {
        MenuHumanDecision::PublishApproved => stored
            .actor_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty()),
        _ => None,
    };
    let author = author_id
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let redeeming =
        stored_approver.is_some() && caller == stored_approver && author == stored_approver;
    if gate.outcome != MenuPublishOutcome::Allowed {
        if redeeming
            && gate.outcome == MenuPublishOutcome::Denied
            && gate.reason == MenuPublishGateReason::SelfApprovalDenied
        {
            return MenuPublishGate {
                outcome: MenuPublishOutcome::Allowed,
                reason: MenuPublishGateReason::ApprovedToPublish,
                ..gate
            };
        }
        return gate;
    }
    let approver = gate
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let self_approved = match (approver, author) {
        (Some(approver), Some(author)) => approver == author,
        _ => true,
    };
    if self_approved && !redeeming {
        return MenuPublishGate {
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::SelfApprovalDenied,
            ..gate
        };
    }
    if stored.decision == MenuHumanDecision::PublishApproved && caller != stored_approver {
        return MenuPublishGate {
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::ApprovalRouteNotSatisfied,
            actor_id: caller.map(str::to_owned),
            ..gate
        };
    }
    gate
}

pub async fn review_decision_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    menu_id: &str,
    input: &MenuReviewDecisionHttpInput,
) -> Result<MenuPublishGate, P::Error> {
    require_actor::<P>(context)?;
    let (stored, stored_gate) = ports
        .pending_review(menu_id, &context.company_id)
        .await?
        .ok_or_else(|| pending_not_found().into())?;
    if stored.id != menu_id {
        return Err(pending_not_found().into());
    }
    if stored.company_id != context.company_id {
        return Err(company_mismatch().into());
    }
    validate_menu_definition(&stored, &context.approved_extension_fields)?;
    let Some(published) = ports.published(&stored.id, &stored.company_id).await? else {
        if stored_gate.assessment.published_version != 0 {
            return Err(no_published_version().into());
        }
        return initial_review_decision(ports, context, stored, stored_gate, input).await;
    };
    validate_menu_definition(&published, &context.approved_extension_fields)?;
    let mut stored_gate = stored_gate;
    if stored_gate.assessment.content_hash.is_empty() {
        stored_gate.assessment.content_hash = stored.content_hash();
    }
    if adjust_narrowing(&published, &stored, &classify_menu_impact(&published, &stored))
        != stored_gate.assessment
    {
        let gate = MenuPublishGate {
            assessment: stored_gate.assessment.clone(),
            decision: input.decision,
            actor_id: context.actor_id.clone(),
            has_publish_permission: context.has_publish_permission,
            version_in_use: input.version_in_use,
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::IdentityMismatch,
        };
        ports.record_denied_gate(&gate).await?;
        return Ok(gate);
    }
    if !context.money_write && publish_is_money_affecting(Some(&published), &stored) {
        let gate = MenuPublishGate {
            assessment: stored_gate.assessment.clone(),
            decision: input.decision,
            actor_id: context.actor_id.clone(),
            has_publish_permission: context.has_publish_permission,
            version_in_use: input.version_in_use,
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::MoneyWriteDenied,
        };
        ports.record_denied_gate(&gate).await?;
        return Ok(gate);
    }
    let record = if stored_gate.decision == MenuHumanDecision::PublishDenied {
        stored_gate.assessment.clone().decide(
            MenuHumanDecision::PublishDenied,
            stored_gate.actor_id.clone(),
            stored_gate.version_in_use,
        )
    } else {
        stored_gate.assessment.clone().decide(
            input.decision,
            context.actor_id.clone(),
            input.version_in_use,
        )
    };
    let author_id = stored_gate
        .actor_id
        .clone()
        .filter(|actor| !actor.trim().is_empty());
    let gate = guard_review_gate(
        gate_menu_publish_routed(
            &stored_gate.assessment,
            &record,
            context.has_publish_permission,
            &context.approver_roles,
            context.organization_approver,
            author_id.as_deref(),
        ),
        author_id.as_deref(),
        &stored_gate,
        context.actor_id.as_deref(),
    );
    match gate.outcome {
        MenuPublishOutcome::Denied => {
            if gate.reason == MenuPublishGateReason::PublishDenied
                && gate
                    .actor_id
                    .as_deref()
                    .is_some_and(|actor| !actor.trim().is_empty())
            {
                ports.save_pending_review(&stored, &gate).await?;
            } else {
                ports.record_denied_gate(&gate).await?;
            }
            Ok(gate)
        }
        MenuPublishOutcome::RequiresReview => {
            ports.save_pending_review(&stored, &gate).await?;
            Ok(gate)
        }
        MenuPublishOutcome::Allowed => {
            let mut definition = stored;
            definition.state = MenuDefinitionState::Published;
            definition.materialize_audiences();
            ports.save_published(&definition, &gate).await?;
            Ok(gate)
        }
    }
}

async fn initial_review_decision<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    stored: MenuDefinition,
    mut stored_gate: MenuPublishGate,
    input: &MenuReviewDecisionHttpInput,
) -> Result<MenuPublishGate, P::Error> {
    if stored_gate.assessment.content_hash.is_empty() {
        stored_gate.assessment.content_hash = stored.content_hash();
    }
    if MenuImpactAssessment::initial(&stored) != stored_gate.assessment {
        let gate = MenuPublishGate {
            assessment: stored_gate.assessment.clone(),
            decision: input.decision,
            actor_id: context.actor_id.clone(),
            has_publish_permission: context.has_publish_permission,
            version_in_use: input.version_in_use,
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::IdentityMismatch,
        };
        ports.record_denied_gate(&gate).await?;
        return Ok(gate);
    }
    if !context.money_write && publish_is_money_affecting(None, &stored) {
        let gate = MenuPublishGate {
            assessment: stored_gate.assessment.clone(),
            decision: input.decision,
            actor_id: context.actor_id.clone(),
            has_publish_permission: context.has_publish_permission,
            version_in_use: input.version_in_use,
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::MoneyWriteDenied,
        };
        ports.record_denied_gate(&gate).await?;
        return Ok(gate);
    }
    let record = if stored_gate.decision == MenuHumanDecision::PublishDenied {
        stored_gate.assessment.clone().decide(
            MenuHumanDecision::PublishDenied,
            stored_gate.actor_id.clone(),
            stored_gate.version_in_use,
        )
    } else {
        stored_gate.assessment.clone().decide(
            input.decision,
            context.actor_id.clone(),
            input.version_in_use,
        )
    };
    let author_id = stored_gate
        .actor_id
        .clone()
        .filter(|actor| !actor.trim().is_empty());
    let gate = guard_review_gate(
        gate_menu_publish_routed(
            &stored_gate.assessment,
            &record,
            context.has_publish_permission,
            &context.approver_roles,
            context.organization_approver,
            author_id.as_deref(),
        ),
        author_id.as_deref(),
        &stored_gate,
        context.actor_id.as_deref(),
    );
    match gate.outcome {
        MenuPublishOutcome::Denied => {
            if gate.reason == MenuPublishGateReason::PublishDenied
                && gate
                    .actor_id
                    .as_deref()
                    .is_some_and(|actor| !actor.trim().is_empty())
            {
                ports.save_pending_review(&stored, &gate).await?;
            } else {
                ports.record_denied_gate(&gate).await?;
            }
            Ok(gate)
        }
        MenuPublishOutcome::RequiresReview => {
            ports.save_pending_review(&stored, &gate).await?;
            Ok(gate)
        }
        MenuPublishOutcome::Allowed => {
            let mut definition = stored;
            definition.state = MenuDefinitionState::Published;
            definition.materialize_audiences();
            ports.save_published(&definition, &gate).await?;
            Ok(gate)
        }
    }
}

pub async fn disable_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    menu_id: &str,
) -> Result<MenuDefinition, P::Error> {
    require_actor::<P>(context)?;
    if !context.has_publish_permission {
        return Err(lifecycle_not_permitted().into());
    }
    if !valid_menu_id(menu_id) {
        return Err(invalid().into());
    }
    disable_menu_definition(
        ports,
        menu_id,
        &context.company_id,
        context.actor_id.as_deref(),
        context.has_publish_permission,
    )
    .await
}

pub async fn uninstall_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    menu_id: &str,
) -> Result<bool, P::Error> {
    require_actor::<P>(context)?;
    if !context.has_publish_permission {
        return Err(lifecycle_not_permitted().into());
    }
    if !valid_menu_id(menu_id) {
        return Err(invalid().into());
    }
    uninstall_menu_definition(
        ports,
        menu_id,
        &context.company_id,
        context.actor_id.as_deref(),
        context.has_publish_permission,
    )
    .await
}

fn require_submission_actor<P: SupplementaryMenuPorts>(
    context: &MenuSubmissionContext,
) -> Result<(), P::Error> {
    let actor = context
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if actor.is_none() || context.company_id.trim().is_empty() {
        return Err(submission_unauthenticated().into());
    }
    Ok(())
}

fn submission_input(
    context: &MenuSubmissionContext,
    menu_id: &str,
    input: &MenuSubmissionHttpInput,
) -> MenuSubmissionInput {
    MenuSubmissionInput {
        menu_id: menu_id.to_owned(),
        company_id: context.company_id.clone(),
        expected_version: input.expected_version,
        approved_extension_fields: context.approved_extension_fields.clone(),
        actor_roles: context.actor_roles.clone(),
        authorized_fields: context.authorized_fields.clone(),
        money_write: context.money_write,
        submission: input.values.clone(),
    }
}

async fn require_submission_money_write<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuSubmissionContext,
    menu_id: &str,
    values: &Value,
) -> Result<(), P::Error> {
    if context.money_write {
        return Ok(());
    }
    let Some(definition) = ports.published(menu_id, &context.company_id).await? else {
        return Ok(());
    };
    if definition.id != menu_id || definition.company_id != context.company_id {
        return Ok(());
    }
    let money = money_field_names(&definition);
    if contains_money_field(values, &money) {
        return Err(submission_money_write_denied().into());
    }
    Ok(())
}

pub async fn validated_submission_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuSubmissionContext,
    menu_id: &str,
    input: &MenuSubmissionHttpInput,
) -> Result<ValidatedMenuSubmission, P::Error> {
    require_submission_actor::<P>(context)?;
    require_submission_money_write(ports, context, menu_id, &input.values).await?;
    validate_menu_submission(ports, &submission_input(context, menu_id, input)).await
}

pub async fn submit_menu_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuSubmissionContext,
    menu_id: &str,
    input: &MenuSubmissionHttpInput,
    idempotency_key: &str,
) -> Result<ValidatedMenuSubmission, P::Error> {
    require_submission_actor::<P>(context)?;
    let actor_id = context
        .actor_id
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    require_submission_money_write(ports, context, menu_id, &input.values).await?;
    submit_menu_submission(
        ports,
        &submission_input(context, menu_id, input),
        actor_id,
        context.branch_id.as_deref(),
        context.department_id.as_deref(),
        idempotency_key,
    )
    .await
}

fn submission_edit_input(
    context: &MenuSubmissionContext,
    menu_id: &str,
    submission_id: i64,
    input: &MenuSubmissionHttpInput,
) -> MenuSubmissionEditInput {
    MenuSubmissionEditInput {
        submission_id,
        menu_id: menu_id.to_owned(),
        company_id: context.company_id.clone(),
        expected_version: input.expected_version,
        approved_extension_fields: context.approved_extension_fields.clone(),
        actor_roles: context.actor_roles.clone(),
        authorized_fields: context.authorized_fields.clone(),
        money_write: context.money_write,
        submission: input.values.clone(),
        write_all_records: context.write_all_records,
        branch_id: context.branch_id.clone(),
        department_id: context.department_id.clone(),
    }
}

pub async fn edit_menu_submission_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuSubmissionContext,
    menu_id: &str,
    submission_id: i64,
    input: &MenuSubmissionHttpInput,
) -> Result<ValidatedMenuSubmission, P::Error> {
    require_submission_actor::<P>(context)?;
    let actor_id = context
        .actor_id
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    require_submission_money_write(ports, context, menu_id, &input.values).await?;
    edit_menu_submission(
        ports,
        &submission_edit_input(context, menu_id, submission_id, input),
        actor_id,
    )
    .await
}

fn require_read_actor<P: SupplementaryMenuPorts>(
    context: &MenuReadContext,
) -> Result<(), P::Error> {
    let actor = context
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if actor.is_none() || context.company_id.trim().is_empty() {
        return Err(submission_unauthenticated().into());
    }
    Ok(())
}

fn submission_read_input(
    context: &MenuReadContext,
    menu_id: &str,
    expected_version: i64,
    export: bool,
) -> MenuSubmissionReadInput {
    MenuSubmissionReadInput {
        menu_id: menu_id.to_owned(),
        company_id: context.company_id.clone(),
        expected_version,
        approved_extension_fields: context.approved_extension_fields.clone(),
        actor_roles: context.actor_roles.clone(),
        authorized_fields: if export {
            context.export_authorized_fields.clone()
        } else {
            context.read_authorized_fields.clone()
        },
        money_allowed: if export {
            context.money_export
        } else {
            context.money_read
        },
        actor_id: context.actor_id.clone(),
        read_all_records: context.read_all_records,
        branch_id: context.branch_id.clone(),
        department_id: context.department_id.clone(),
    }
}

pub async fn read_menu_submissions_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuReadContext,
    menu_id: &str,
    expected_version: i64,
) -> Result<Vec<VisibleMenuSubmission>, P::Error> {
    require_read_actor::<P>(context)?;
    if !menu_visible(&context.visible_menu_ids, menu_id) {
        return Err(menu_not_visible().into());
    }
    let rows = read_menu_submissions(
        ports,
        &submission_read_input(context, menu_id, expected_version, false),
    )
    .await?;
    Ok(rows)
}

pub async fn export_menu_submissions_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuReadContext,
    menu_id: &str,
    expected_version: i64,
) -> Result<Vec<VisibleMenuSubmission>, P::Error> {
    require_read_actor::<P>(context)?;
    if !menu_visible(&context.visible_menu_ids, menu_id) {
        return Err(menu_not_visible().into());
    }
    let rows = export_menu_submissions(
        ports,
        &submission_read_input(context, menu_id, expected_version, true),
    )
    .await?;
    Ok(rows)
}

fn parse_submission_input(body: &Value) -> Result<MenuSubmissionHttpInput, BusinessError> {
    let object = body.as_object().ok_or_else(invalid)?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if !keys.is_subset(&BTreeSet::from(["expectedVersion", "values"])) {
        return Err(invalid());
    }
    let expected_version = object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .ok_or_else(invalid)?;
    let values = object
        .get("values")
        .filter(|value| value.is_object())
        .ok_or_else(invalid)?
        .clone();
    Ok(MenuSubmissionHttpInput {
        expected_version,
        values,
    })
}

pub fn supplementary_menu_http_router(
    targets: Vec<SupplementaryMenuHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/publish-initial",
            post(publish_initial),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/publish",
            post(publish),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/pending-review",
            get(pending_review),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/assessments",
            get(assessments),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/permission-impact",
            post(permission_impact_preview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/published",
            get(published_list),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/published",
            get(published),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/published/workspace",
            get(published_workspace),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/workspace-preview",
            get(workspace_preview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/pending-review/decisions",
            post(review_decision),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/submissions",
            get(submission_reads).post(submission),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/submissions/export",
            get(submission_export),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/submissions/{submission_id}",
            post(submission_edit),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/disable",
            post(disable),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/uninstall",
            post(uninstall),
        )
        .with_state(Arc::new(SupplementaryMenuHttpState {
            targets: configured,
        })))
}

async fn decode_publish(
    request: Request,
    initial: bool,
) -> Result<MenuPublishHttpInput, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    parse_publish_input(&body, initial)
}

async fn publish_initial(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        let input = decode_publish(request, true).await?;
        let gate = target
            .backend
            .publish_initial(SupplementaryMenuPublishHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: key.as_str(),
                input,
            })
            .await?;
        if gate.outcome == MenuPublishOutcome::Denied {
            return Err(if gate.reason == MenuPublishGateReason::MoneyWriteDenied {
                money_write_denied()
            } else {
                initial_denied_error(gate.reason)
            });
        }
        Ok(serde_json::json!({"data": serde_json::to_value(gate).map_err(|_| invalid())?}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn publish(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        let input = decode_publish(request, false).await?;
        let gate = target
            .backend
            .publish(SupplementaryMenuPublishHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: key.as_str(),
                input,
            })
            .await?;
        if gate.outcome == MenuPublishOutcome::Denied
            && gate.reason == MenuPublishGateReason::MoneyWriteDenied
        {
            return Err(money_write_denied());
        }
        Ok(serde_json::json!({"data": serde_json::to_value(gate).map_err(|_| invalid())?}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn pending_review(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if menu_id.is_empty()
            || menu_id.chars().count() > 180
            || menu_id.chars().any(char::is_control)
        {
            return Err(invalid());
        }
        let found = target
            .backend
            .pending_review(SupplementaryMenuPendingReviewHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
            })
            .await?
            .ok_or_else(pending_not_found)?;
        Ok(serde_json::json!({"data": {
            "definition": serde_json::to_value(found.0).map_err(|_| invalid())?,
            "gate": serde_json::to_value(found.1).map_err(|_| invalid())?
        }}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

fn parse_assessments_limit(query: Option<&str>) -> Result<usize, BusinessError> {
    let Some(raw) = query else {
        return Ok(100);
    };
    if raw.is_empty() || raw.chars().count() > 64 {
        return Err(invalid());
    }
    let mut limit = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            return Err(invalid());
        }
        let (name, value) = pair.split_once('=').ok_or_else(invalid)?;
        if name != "limit" || value.is_empty() || limit.is_some() {
            return Err(invalid());
        }
        if !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(invalid());
        }
        limit = Some(value.parse::<usize>().map_err(|_| invalid())?);
    }
    let limit = limit.ok_or_else(invalid)?;
    if !(1..=100).contains(&limit) {
        return Err(invalid());
    }
    Ok(limit)
}

async fn assessments(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if !valid_menu_id(&menu_id) {
            return Err(invalid());
        }
        let limit = parse_assessments_limit(query.as_deref())?;
        let items = target
            .backend
            .assessments(SupplementaryMenuAssessmentsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
                limit,
            })
            .await?;
        Ok(serde_json::json!({"data": {"items": serde_json::to_value(items).map_err(|_| invalid())?}}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn decode_permission_impact(
    request: Request,
) -> Result<MenuPermissionImpactHttpInput, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    let object = body.as_object().ok_or_else(invalid)?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if !keys.is_subset(&BTreeSet::from(["definition"])) {
        return Err(invalid());
    }
    let definition = object
        .get("definition")
        .filter(|value| value.is_object())
        .ok_or_else(invalid)?
        .clone();
    Ok(MenuPermissionImpactHttpInput { definition })
}

async fn permission_impact_preview(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        if !valid_menu_id(&menu_id) {
            return Err(invalid());
        }
        let input = decode_permission_impact(request).await?;
        let impact = target
            .backend
            .permission_impact(SupplementaryMenuPermissionImpactHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
                key: key.as_str(),
                input,
            })
            .await?;
        Ok(serde_json::json!({"data": serde_json::to_value(impact).map_err(|_| invalid())?}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

fn valid_menu_id(menu_id: &str) -> bool {
    !menu_id.is_empty() && menu_id.chars().count() <= 180 && !menu_id.chars().any(char::is_control)
}

async fn published(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if !valid_menu_id(&menu_id) {
            return Err(invalid());
        }
        let found = target
            .backend
            .published(SupplementaryMenuPublishedHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
            })
            .await?
            .ok_or_else(published_not_found)?;
        Ok(serde_json::json!({"data": {
            "definition": serde_json::to_value(found).map_err(|_| invalid())?
        }}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn published_workspace(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if !valid_menu_id(&menu_id) {
            return Err(invalid());
        }
        let workspace = target
            .backend
            .published_workspace(SupplementaryMenuPublishedWorkspaceHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
            })
            .await?
            .ok_or_else(published_not_found)?;
        Ok(serde_json::json!({"data": serde_json::to_value(workspace).map_err(|_| invalid())?}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn workspace_preview(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if !valid_menu_id(&menu_id) {
            return Err(invalid());
        }
        let version = parse_read_version(query.as_deref())?;
        let view = target
            .backend
            .workspace_preview(SupplementaryMenuWorkspacePreviewHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
                version,
            })
            .await?
            .ok_or_else(preview_not_found)?;
        Ok(serde_json::json!({"data": serde_json::to_value(view).map_err(|_| invalid())?}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

fn parse_list_cursor(query: Option<&str>) -> Result<Option<String>, BusinessError> {
    let Some(raw) = query else {
        return Ok(None);
    };
    if raw.is_empty() || raw.chars().count() > 512 {
        return Err(invalid());
    }
    let mut cursor = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            return Err(invalid());
        }
        let (name, value) = pair.split_once('=').ok_or_else(invalid)?;
        if name != "cursor" || value.is_empty() || cursor.is_some() {
            return Err(invalid());
        }
        cursor = Some(value.to_owned());
    }
    Ok(cursor)
}

async fn published_list(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let token = parse_list_cursor(query.as_deref())?;
        let after_id = token.as_deref().map(decode_menu_cursor).transpose()?;
        let page = target
            .backend
            .list_published(SupplementaryMenuPublishedListHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                after_id: after_id.as_deref(),
            })
            .await?;
        Ok(serde_json::json!({"data": {
            "items": serde_json::to_value(&page.items).map_err(|_| invalid())?,
            "nextCursor": page.next_cursor
        }}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn decode_review_decision(
    request: Request,
) -> Result<MenuReviewDecisionHttpInput, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    parse_review_decision_input(&body)
}

async fn review_decision(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if !valid_menu_id(&menu_id) {
            return Err(invalid());
        }
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        let input = decode_review_decision(request).await?;
        let gate = target
            .backend
            .review_decision(SupplementaryMenuReviewDecisionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
                key: key.as_str(),
                input,
            })
            .await?;
        if gate.outcome == MenuPublishOutcome::Denied
            && gate.reason == MenuPublishGateReason::MoneyWriteDenied
        {
            return Err(money_write_denied());
        }
        if gate.outcome == MenuPublishOutcome::Denied
            && gate.reason == MenuPublishGateReason::IdentityMismatch
            && gate.version_in_use == gate.assessment.published_version
        {
            return Err(stored_assessment_mismatch());
        }
        Ok(serde_json::json!({"data": serde_json::to_value(gate).map_err(|_| invalid())?}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn disable(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let has_query = request.uri().query().is_some();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if has_query || !valid_menu_id(&menu_id) {
            return Err(invalid());
        }
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        let definition = target
            .backend
            .disable(SupplementaryMenuLifecycleHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
                key: key.as_str(),
            })
            .await?;
        Ok(serde_json::json!({"data": {
            "definition": serde_json::to_value(definition).map_err(|_| invalid())?
        }}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn uninstall(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let has_query = request.uri().query().is_some();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if has_query || !valid_menu_id(&menu_id) {
            return Err(invalid());
        }
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        let removed = target
            .backend
            .uninstall(SupplementaryMenuLifecycleHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
                key: key.as_str(),
            })
            .await?;
        Ok(serde_json::json!({"data": {"removed": removed}}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn decode_submission(request: Request) -> Result<MenuSubmissionHttpInput, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    parse_submission_input(&body)
}

fn validated_submission_json(validated: &ValidatedMenuSubmission) -> Value {
    let values: BTreeMap<String, Value> = validated
        .values
        .iter()
        .map(|(name, value)| (name.clone(), value.as_json()))
        .collect();
    let extension_values: BTreeMap<String, Value> = validated
        .extension_values
        .iter()
        .map(|(name, value)| (name.clone(), value.as_json()))
        .collect();
    serde_json::json!({
        "menuId": validated.menu_id,
        "companyId": validated.company_id,
        "version": validated.version,
        "collection": validated.collection,
        "values": values,
        "extensionValues": extension_values,
    })
}

async fn submission(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if !valid_menu_id(&menu_id) {
            return Err(invalid());
        }
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        let input = decode_submission(request).await?;
        let validated = target
            .backend
            .submit(SupplementaryMenuSubmissionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
                key: key.as_str(),
                input,
            })
            .await?;
        Ok(serde_json::json!({"data": validated_submission_json(&validated)}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn submission_edit(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id, submission_id_text)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if !valid_menu_id(&menu_id) {
            return Err(invalid());
        }
        let submission_id: i64 = submission_id_text.parse().map_err(|_| invalid())?;
        if submission_id < 1 {
            return Err(invalid());
        }
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        let input = decode_submission(request).await?;
        let validated = target
            .backend
            .edit_submission(SupplementaryMenuSubmissionEditHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
                submission_id,
                key: key.as_str(),
                input,
            })
            .await?;
        Ok(serde_json::json!({"data": validated_submission_json(&validated)}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

fn parse_read_version(query: Option<&str>) -> Result<i64, BusinessError> {
    let raw = query.ok_or_else(invalid)?;
    if raw.is_empty() || raw.chars().count() > 64 {
        return Err(invalid());
    }
    let mut version = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            return Err(invalid());
        }
        let (name, value) = pair.split_once('=').ok_or_else(invalid)?;
        if name != "version" || value.is_empty() || version.is_some() {
            return Err(invalid());
        }
        if !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(invalid());
        }
        version = Some(value.parse::<i64>().map_err(|_| invalid())?);
    }
    let version = version.ok_or_else(invalid)?;
    if version < 1 {
        return Err(invalid());
    }
    Ok(version)
}

fn visible_submissions_json(rows: &[VisibleMenuSubmission]) -> Value {
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            let values: BTreeMap<String, Value> = row
                .values
                .iter()
                .map(|(name, value)| (name.clone(), value.as_json()))
                .collect();
            serde_json::json!({
                "id": row.id,
                "menuId": row.menu_id,
                "companyId": row.company_id,
                "version": row.version,
                "actorId": row.actor_id,
                "values": values,
            })
        })
        .collect();
    serde_json::json!({"data": {"items": items}})
}

async fn submission_reads(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if !valid_menu_id(&menu_id) {
            return Err(invalid());
        }
        let expected_version = parse_read_version(query.as_deref())?;
        let rows = target
            .backend
            .list_submissions(SupplementaryMenuSubmissionReadHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
                expected_version,
            })
            .await?;
        Ok(visible_submissions_json(&rows))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn submission_export(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if !valid_menu_id(&menu_id) {
            return Err(invalid());
        }
        let expected_version = parse_read_version(query.as_deref())?;
        let rows = target
            .backend
            .export_submissions(SupplementaryMenuSubmissionReadHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
                expected_version,
            })
            .await?;
        Ok(visible_submissions_json(&rows))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::application_supplementary_menu::{
        MenuDraftRecord, MenuSubmissionEditRecord, MenuSubmissionRecord, StoredMenuSubmission,
    };
    use crate::supplementary_menu::domain_supplementary_menu::MenuDefinitionState;
    use crate::workspace::workspace_document::{DocumentNode, NodePropValue, PageDocument};
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Default)]
    struct Fake {
        published: Option<MenuDefinition>,
        published_gate: Option<MenuPublishGate>,
        denied_gates: Vec<MenuPublishGate>,
        pending: Option<(MenuDefinition, MenuPublishGate)>,
        draft: Option<MenuDraftRecord>,
        submissions: Vec<MenuSubmissionRecord>,
        stored: Vec<StoredMenuSubmission>,
        deny_submission: bool,
        published_list: Vec<MenuDefinition>,
        workspace_document: Option<WorkspaceDocument>,
        workspace_input: Option<WorkspaceProjectionInput>,
        preview_projected: Option<ProjectedSchema>,
        preview_input: Option<WorkspacePreviewInput>,
        raw: bool,
    }

    impl SupplementaryMenuPorts for Fake {
        type Error = BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            if self.raw {
                return Ok(self.published.clone());
            }
            Ok(self
                .published
                .clone()
                .filter(|value| value.id == menu_id && value.company_id == company_id))
        }

        async fn list_published(
            &mut self,
            company_id: &str,
            after_id: Option<&str>,
            limit: usize,
        ) -> Result<Vec<MenuDefinition>, BusinessError> {
            let mut values: Vec<MenuDefinition> = self
                .published_list
                .iter()
                .filter(|value| {
                    (self.raw
                        || (value.company_id == company_id
                            && value.state == MenuDefinitionState::Published))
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
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, BusinessError> {
            Ok(self
                .pending
                .clone()
                .filter(|(value, _)| value.id == menu_id && value.company_id == company_id))
        }

        async fn save_pending_review(
            &mut self,
            draft: &MenuDefinition,
            gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            self.pending = Some((draft.clone(), gate.clone()));
            Ok(())
        }

        async fn save_published(
            &mut self,
            value: &MenuDefinition,
            gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            self.published = Some(value.clone());
            self.published_gate = Some(gate.clone());
            self.pending = None;
            Ok(())
        }

        async fn record_denied_gate(
            &mut self,
            gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            self.denied_gates.push(gate.clone());
            Ok(())
        }

        async fn stored_assessments(
            &mut self,
            company_id: &str,
            menu_id: &str,
            limit: usize,
        ) -> Result<Vec<MenuPublishGate>, BusinessError> {
            let mut gates: Vec<MenuPublishGate> = self
                .denied_gates
                .iter()
                .filter(|gate| {
                    gate.assessment.company_id == company_id && gate.assessment.menu_id == menu_id
                })
                .cloned()
                .collect();
            gates.reverse();
            gates.truncate(limit);
            Ok(gates)
        }

        async fn save_draft(&mut self, draft: &MenuDraftRecord) -> Result<(), BusinessError> {
            self.draft = Some(draft.clone());
            Ok(())
        }

        async fn load_draft(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, BusinessError> {
            Ok(self.draft.clone().filter(|value| {
                value.definition.id == menu_id && value.definition.company_id == company_id
            }))
        }

        async fn save_submission(
            &mut self,
            record: &MenuSubmissionRecord,
        ) -> Result<(), BusinessError> {
            if self.deny_submission {
                return Err(submission_unavailable());
            }
            self.submissions.push(record.clone());
            Ok(())
        }

        async fn stored_submissions(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
            version: i64,
            limit: usize,
        ) -> Result<Vec<StoredMenuSubmission>, BusinessError> {
            let mut rows: Vec<StoredMenuSubmission> = self
                .stored
                .iter()
                .filter(|row| row.version == version)
                .cloned()
                .collect();
            rows.truncate(limit);
            Ok(rows)
        }

        async fn update_submission(
            &mut self,
            record: &MenuSubmissionEditRecord,
        ) -> Result<(), BusinessError> {
            let not_found = || {
                BusinessError::new(
                    FailureKind::NotFound,
                    "MENU_SUBMISSION_NOT_FOUND",
                    "No editable supplementary menu submission exists for this menu.",
                )
            };
            let Some(row) = self.stored.iter_mut().find(|row| {
                row.id == record.submission_id && row.version == record.submission.version
            }) else {
                return Err(not_found());
            };
            let owner = row.actor_id == record.editor_id;
            let in_scope = record.write_all_records
                || owner
                || crate::supplementary_menu::application_supplementary_menu::same_placement(
                    record.branch_id.as_deref(),
                    record.department_id.as_deref(),
                    row.branch_id.as_deref(),
                    row.department_id.as_deref(),
                );
            if !in_scope || (!record.write_all_records && !owner) {
                return Err(not_found());
            }
            row.values = record
                .submission
                .values
                .iter()
                .map(|(name, value)| (name.clone(), value.as_json()))
                .collect();
            Ok(())
        }
    }

    struct Backend {
        store: Arc<tokio::sync::Mutex<Fake>>,
        context: Arc<tokio::sync::Mutex<MenuPublishContext>>,
        keys: Arc<Mutex<Vec<String>>>,
    }

    impl SupplementaryMenuHttpBackend for Backend {
        fn publish_initial<'a>(
            &'a self,
            request: SupplementaryMenuPublishHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate> {
            Box::pin(async move {
                self.keys.lock().unwrap().push(request.key.to_owned());
                let context = self.context.lock().await.clone();
                let mut store = self.store.lock().await;
                publish_initial_http(&mut *store, &context, &request.input).await
            })
        }

        fn publish<'a>(
            &'a self,
            request: SupplementaryMenuPublishHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate> {
            Box::pin(async move {
                self.keys.lock().unwrap().push(request.key.to_owned());
                let context = self.context.lock().await.clone();
                let mut store = self.store.lock().await;
                publish_http(&mut *store, &context, &request.input).await
            })
        }

        fn pending_review<'a>(
            &'a self,
            request: SupplementaryMenuPendingReviewHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, Option<(MenuDefinition, MenuPublishGate)>> {
            Box::pin(async move {
                let context = self.context.lock().await.clone();
                let mut store = self.store.lock().await;
                pending_review_http(&mut *store, &context, request.menu_id).await
            })
        }

        fn assessments<'a>(
            &'a self,
            request: SupplementaryMenuAssessmentsHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, Vec<MenuPublishGate>> {
            Box::pin(async move {
                let context = self.context.lock().await.clone();
                let mut store = self.store.lock().await;
                list_assessments_http(&mut *store, &context, request.menu_id, request.limit).await
            })
        }

        fn published<'a>(
            &'a self,
            request: SupplementaryMenuPublishedHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, Option<MenuDefinition>> {
            Box::pin(async move {
                let context = self.context.lock().await.clone();
                let mut store = self.store.lock().await;
                published_http(&mut *store, &context, request.menu_id).await
            })
        }

        fn published_workspace<'a>(
            &'a self,
            request: SupplementaryMenuPublishedWorkspaceHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, Option<PublishedWorkspace>> {
            Box::pin(async move {
                let context = self.context.lock().await.clone();
                let mut store = self.store.lock().await;
                let Some(document) = store.workspace_document.clone() else {
                    return Ok(None);
                };
                let Some(input) = store.workspace_input.clone() else {
                    return Ok(None);
                };
                published_workspace_http(
                    &mut *store,
                    &context,
                    request.menu_id,
                    &document,
                    &input,
                    "page-main",
                )
                .await
            })
        }

        fn workspace_preview<'a>(
            &'a self,
            request: SupplementaryMenuWorkspacePreviewHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, Option<ProjectedWorkspaceDocument>> {
            Box::pin(async move {
                let context = self.context.lock().await.clone();
                let mut store = self.store.lock().await;
                let Some(document) = store.workspace_document.clone() else {
                    return Ok(None);
                };
                let Some(projected) = store.preview_projected.clone() else {
                    return Ok(None);
                };
                let Some(input) = store.preview_input.clone() else {
                    return Ok(None);
                };
                workspace_preview_http(
                    &mut *store,
                    &context,
                    request.menu_id,
                    &document,
                    &projected,
                    &input,
                )
                .await
            })
        }

        fn list_published<'a>(
            &'a self,
            request: SupplementaryMenuPublishedListHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, MenuPublishedListPage> {
            Box::pin(async move {
                let context = self.context.lock().await.clone();
                let mut store = self.store.lock().await;
                let definitions = list_published_http(
                    &mut *store,
                    &context,
                    request.after_id,
                    crate::supplementary_menu::application_supplementary_menu::MENU_PUBLISHED_RAW_BATCH,
                )
                .await?;
                Ok(MenuPublishedListPage {
                    items: definitions
                        .into_iter()
                        .map(|definition| MenuPublishedSummary {
                            id: definition.id,
                            title: definition.title,
                            version: definition.version,
                        })
                        .collect(),
                    next_cursor: None,
                })
            })
        }

        fn review_decision<'a>(
            &'a self,
            request: SupplementaryMenuReviewDecisionHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate> {
            Box::pin(async move {
                self.keys.lock().unwrap().push(request.key.to_owned());
                let context = self.context.lock().await.clone();
                let mut store = self.store.lock().await;
                review_decision_http(&mut *store, &context, request.menu_id, &request.input).await
            })
        }

        fn submit<'a>(
            &'a self,
            request: SupplementaryMenuSubmissionHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, ValidatedMenuSubmission> {
            Box::pin(async move {
                self.keys.lock().unwrap().push(request.key.to_owned());
                let publish = self.context.lock().await.clone();
                let context = MenuSubmissionContext {
                    actor_id: publish.actor_id.clone(),
                    company_id: publish.company_id.clone(),
                    approved_extension_fields: publish.approved_extension_fields.clone(),
                    actor_roles: ["managers".to_owned()].into_iter().collect(),
                    authorized_fields: ["note".to_owned()].into_iter().collect(),
                    money_write: false,
                    write_all_records: false,
                    branch_id: None,
                    department_id: None,
                };
                let mut store = self.store.lock().await;
                submit_menu_http(
                    &mut *store,
                    &context,
                    request.menu_id,
                    &request.input,
                    request.key,
                )
                .await
            })
        }

        fn edit_submission<'a>(
            &'a self,
            request: SupplementaryMenuSubmissionEditHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, ValidatedMenuSubmission> {
            Box::pin(async move {
                self.keys.lock().unwrap().push(request.key.to_owned());
                let publish = self.context.lock().await.clone();
                let context = MenuSubmissionContext {
                    actor_id: publish.actor_id.clone(),
                    company_id: publish.company_id.clone(),
                    approved_extension_fields: publish.approved_extension_fields.clone(),
                    actor_roles: ["managers".to_owned()].into_iter().collect(),
                    authorized_fields: ["note".to_owned()].into_iter().collect(),
                    money_write: false,
                    write_all_records: false,
                    branch_id: None,
                    department_id: None,
                };
                let mut store = self.store.lock().await;
                edit_menu_submission_http(
                    &mut *store,
                    &context,
                    request.menu_id,
                    request.submission_id,
                    &request.input,
                )
                .await
            })
        }

        fn list_submissions<'a>(
            &'a self,
            request: SupplementaryMenuSubmissionReadHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, Vec<VisibleMenuSubmission>> {
            Box::pin(async move {
                let publish = self.context.lock().await.clone();
                let context = MenuReadContext {
                    actor_id: publish.actor_id.clone(),
                    company_id: publish.company_id.clone(),
                    visible_menu_ids: publish.visible_menu_ids.clone(),
                    read_all_records: false,
                    approved_extension_fields: publish.approved_extension_fields.clone(),
                    actor_roles: ["managers".to_owned()].into_iter().collect(),
                    read_authorized_fields: ["note".to_owned()].into_iter().collect(),
                    export_authorized_fields: ["note".to_owned()].into_iter().collect(),
                    money_read: false,
                    money_export: false,
                    branch_id: None,
                    department_id: None,
                };
                let mut store = self.store.lock().await;
                read_menu_submissions_http(
                    &mut *store,
                    &context,
                    request.menu_id,
                    request.expected_version,
                )
                .await
            })
        }

        fn export_submissions<'a>(
            &'a self,
            request: SupplementaryMenuSubmissionReadHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, Vec<VisibleMenuSubmission>> {
            Box::pin(async move {
                let publish = self.context.lock().await.clone();
                let context = MenuReadContext {
                    actor_id: publish.actor_id.clone(),
                    company_id: publish.company_id.clone(),
                    visible_menu_ids: publish.visible_menu_ids.clone(),
                    read_all_records: false,
                    approved_extension_fields: publish.approved_extension_fields.clone(),
                    actor_roles: ["managers".to_owned()].into_iter().collect(),
                    read_authorized_fields: ["note".to_owned()].into_iter().collect(),
                    export_authorized_fields: ["note".to_owned()].into_iter().collect(),
                    money_read: false,
                    money_export: false,
                    branch_id: None,
                    department_id: None,
                };
                let mut store = self.store.lock().await;
                export_menu_submissions_http(
                    &mut *store,
                    &context,
                    request.menu_id,
                    request.expected_version,
                )
                .await
            })
        }
    }

    fn context() -> MenuPublishContext {
        MenuPublishContext {
            actor_id: Some("editor-1".to_owned()),
            company_id: "company".to_owned(),
            has_publish_permission: true,
            money_write: false,
            visible_menu_ids: [
                "menu-shift-record".to_owned(),
                "menu-a".to_owned(),
                "menu-b".to_owned(),
                "menu-c".to_owned(),
            ]
            .into_iter()
            .collect(),
            approved_extension_fields: ["shift.note".to_owned(), "shift.extra".to_owned()]
                .into_iter()
                .collect(),
            approver_roles: ["auditors".to_owned(), "managers".to_owned()]
                .into_iter()
                .collect(),
            organization_approver: true,
            author_id: Some("author-1".to_owned()),
        }
    }

    fn draft(version: i64, title: &str, required: bool, collection: &str) -> Value {
        serde_json::json!({
            "id": "menu-shift-record",
            "companyId": "company",
            "title": title,
            "version": version,
            "storage": {"collection": collection},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": required,
                 "extensionField": "shift.note"}
            ]
        })
    }

    fn publish_body(draft: Value, decision: &str, version_in_use: i64) -> String {
        serde_json::json!({"draft": draft, "decision": decision, "versionInUse": version_in_use})
            .to_string()
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    fn post(path: &str, key: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn get_pending(menu_id: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/agent/supplementary-menus/{menu_id}/pending-review HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nConnection: close\r\n\r\n"
        )
    }

    async fn reread_published(store: &Arc<tokio::sync::Mutex<Fake>>) -> Option<MenuDefinition> {
        store
            .lock()
            .await
            .published("menu-shift-record", "company")
            .await
            .unwrap()
    }

    #[test]
    fn configuration_requires_distinct_exact_holdings() {
        let backend: Arc<dyn SupplementaryMenuHttpBackend> = Arc::new(Backend {
            store: Arc::new(tokio::sync::Mutex::new(Fake {
                published: None,
                published_gate: None,
                pending: None,
                draft: None,
                ..Default::default()
            })),
            context: Arc::new(tokio::sync::Mutex::new(context())),
            keys: Arc::new(Mutex::new(Vec::new())),
        });
        let target = || SupplementaryMenuHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(supplementary_menu_http_router(vec![target()]).is_ok());
        assert!(supplementary_menu_http_router(vec![target(), target()]).is_err());
        assert!(
            supplementary_menu_http_router(vec![SupplementaryMenuHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
        assert!(supplementary_menu_http_router(vec![]).is_err());
        assert!(
            supplementary_menu_http_router(vec![SupplementaryMenuHttpTarget {
                host: String::new(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            supplementary_menu_http_router(vec![SupplementaryMenuHttpTarget {
                holding_slug: "Acme".into(),
                ..target()
            }])
            .is_err()
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_router_rejects_unregistered_targets_and_wrong_origin() {
        let store = Arc::new(tokio::sync::Mutex::new(Fake::default()));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_review_backend(store, ctx, keys).await;
        let base = "/api/v1/holdings/acme/agent/supplementary-menus/menu-shift-record/published";
        let get = |path: &str, host: &str, origin: Option<&str>| {
            let origin = origin
                .map(|value| format!("Origin: {value}\r\n"))
                .unwrap_or_default();
            format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: close\r\n\r\n")
        };
        let (status, body) = http(
            addr,
            get(base, "other.example.test", Some("https://acme.example.test")),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        let unknown_slug =
            "/api/v1/holdings/other/agent/supplementary-menus/menu-shift-record/published";
        let (status, body) = http(
            addr,
            get(
                unknown_slug,
                "acme.example.test",
                Some("https://acme.example.test"),
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        let (status, body) = http(
            addr,
            get(base, "acme.example.test", Some("https://evil.example.test")),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, body) = http(addr, get(base, "acme.example.test", None)).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        server.abort();
    }

    #[test]
    fn parse_rejects_client_actor_company_and_permission_claims() {
        let base = serde_json::json!({
            "draft": draft(1, "Shift record", true, "ext_shift_records"),
            "decision": "publish-approved",
            "versionInUse": 0
        });
        assert!(parse_publish_input(&base, false).is_ok());
        for field in [
            "actorId",
            "companyId",
            "hasPublishPermission",
            "moneyWrite",
            "approverRoles",
            "organizationApprover",
            "authorId",
        ] {
            let mut claimed = base.clone();
            claimed[field] = serde_json::json!("forged");
            assert!(parse_publish_input(&claimed, false).is_err(), "{field}");
        }
        let bad_decision = serde_json::json!({
            "draft": draft(1, "Shift record", true, "ext_shift_records"),
            "decision": "approve-please",
            "versionInUse": 0
        });
        assert!(parse_publish_input(&bad_decision, false).is_err());
        let missing_version = serde_json::json!({
            "draft": draft(2, "Shift notes", true, "ext_shift_records"),
            "decision": "publish-approved"
        });
        assert!(parse_publish_input(&missing_version, false).is_err());
        assert!(parse_publish_input(&missing_version, true).is_ok());
    }

    #[tokio::test]
    async fn publish_initial_money_denial_maps_to_403_after_commit() {
        let store = Arc::new(tokio::sync::Mutex::new(Fake::default()));
        let ctx = Arc::new(tokio::sync::Mutex::new(publish_context(false)));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let backend: Arc<dyn SupplementaryMenuHttpBackend> = Arc::new(Backend {
            store: store.clone(),
            context: ctx.clone(),
            keys: keys.clone(),
        });
        let router = supplementary_menu_http_router(vec![SupplementaryMenuHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let path = "/api/v1/holdings/acme/agent/supplementary-menus/publish-initial";
        let body = publish_body(money_draft(1, "Shift record"), "publish-approved", 0);
        let (status, body) = http(addr, post(path, "money-key-1", &body)).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_MONEY_WRITE_DENIED");
        let denied_gates = store.lock().await.denied_gates.clone();
        assert_eq!(denied_gates.len(), 1);
        assert_eq!(
            denied_gates[0].reason,
            MenuPublishGateReason::MoneyWriteDenied
        );
        assert!(reread_published(&store).await.is_none());
        server.abort();
    }

    #[tokio::test]
    async fn assessments_route_requires_publish_permission_and_bounds_limit() {
        let store = Arc::new(tokio::sync::Mutex::new(Fake::default()));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let backend: Arc<dyn SupplementaryMenuHttpBackend> = Arc::new(Backend {
            store: store.clone(),
            context: ctx.clone(),
            keys: keys.clone(),
        });
        let router = supplementary_menu_http_router(vec![SupplementaryMenuHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let initial_path = "/api/v1/holdings/acme/agent/supplementary-menus/publish-initial";
        let denied = publish_body(
            draft(1, "Shift record", true, "ext_shift_records"),
            "publish-denied",
            0,
        );
        let (status, body) = http(addr, post(initial_path, "audit-key-1", &denied)).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_INITIAL_DENIED");
        let get_assessments = |query: &str| {
            format!(
                "GET /api/v1/holdings/acme/agent/supplementary-menus/menu-shift-record/assessments{query} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nConnection: close\r\n\r\n"
            )
        };
        let (status, body) = http(addr, get_assessments("")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["items"].as_array().unwrap().len(), 1);
        assert_eq!(body["data"]["items"][0]["reason"], "publish-denied");
        let (status, body) = http(addr, get_assessments("?limit=0")).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "SUPPLEMENTARY_MENU_REQUEST_INVALID");
        let (status, body) = http(addr, get_assessments("?limit=1&limit=2")).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "SUPPLEMENTARY_MENU_REQUEST_INVALID");
        ctx.lock().await.has_publish_permission = false;
        let (status, body) = http(addr, get_assessments("")).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "MENU_AUDIT_NOT_PERMITTED");
        server.abort();
    }

    #[tokio::test]
    async fn http_publish_flow_gates_and_persists_through_ports() {
        let store = Arc::new(tokio::sync::Mutex::new(Fake {
            published: None,
            published_gate: None,
            pending: None,
            draft: None,
            ..Default::default()
        }));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let backend: Arc<dyn SupplementaryMenuHttpBackend> = Arc::new(Backend {
            store: store.clone(),
            context: ctx.clone(),
            keys: keys.clone(),
        });
        let router = supplementary_menu_http_router(vec![SupplementaryMenuHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let initial_path = "/api/v1/holdings/acme/agent/supplementary-menus/publish-initial";
        let publish_path = "/api/v1/holdings/acme/agent/supplementary-menus/publish";

        let pending = publish_body(
            draft(1, "Shift record", true, "ext_shift_records"),
            "pending",
            0,
        );
        let (status, body) = http(addr, post(initial_path, "menu-key-1", &pending)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "requires-review");
        assert_eq!(body["data"]["reason"], "unknown-impact");
        assert_eq!(body["data"]["decision"], "pending");
        assert!(reread_published(&store).await.is_none());
        let denied_gates = store.lock().await.denied_gates.clone();
        assert!(denied_gates.is_empty());
        let pending_gate = store.lock().await.pending.clone().unwrap();
        assert_eq!(pending_gate.1.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(
            pending_gate.1.reason,
            MenuPublishGateReason::UnknownImpact
        );
        assert_eq!(pending_gate.1.decision, MenuHumanDecision::Pending);

        ctx.lock().await.has_publish_permission = false;
        let approved = publish_body(
            draft(1, "Shift record", true, "ext_shift_records"),
            "publish-approved",
            0,
        );
        let (status, body) = http(addr, post(initial_path, "menu-key-2", &approved)).await;
        assert_eq!(status, 403);
        assert_eq!(
            body["error"]["code"],
            "MENU_PUBLISH_INITIAL_MISSING_PERMISSION"
        );
        assert!(reread_published(&store).await.is_none());
        let denied_gates = store.lock().await.denied_gates.clone();
        assert_eq!(denied_gates.len(), 1);
        assert_eq!(
            denied_gates[0].reason,
            MenuPublishGateReason::MissingPermission
        );
        assert_eq!(denied_gates[0].decision, MenuHumanDecision::PublishApproved);
        ctx.lock().await.has_publish_permission = true;

        let initial_definition = seeded_definition(1, "Shift record", false);
        seed_authored_pending(
            &store,
            authored_pending(
                initial_definition.clone(),
                MenuImpactAssessment::initial(&initial_definition),
                "author-1",
            ),
        )
        .await;
        let (status, body) = http(addr, post(initial_path, "menu-key-3", &approved)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "allowed");
        assert_eq!(body["data"]["reason"], "approved-to-publish");
        assert_eq!(body["data"]["assessment"]["publishedVersion"], 0);
        let saved = reread_published(&store).await.unwrap();
        assert_eq!(saved.version, 1);
        assert_eq!(saved.state, MenuDefinitionState::Published);

        let (status, body) = http(addr, get_pending("menu-shift-record")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_PENDING_NOT_FOUND");

        let low = publish_body(
            draft(2, "Shift notes", true, "ext_shift_records"),
            "publish-approved",
            1,
        );
        let (status, body) = http(addr, post(publish_path, "menu-key-4", &low)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "allowed");
        assert_eq!(body["data"]["assessment"]["impact"]["level"], "low");
        let saved = reread_published(&store).await.unwrap();
        assert_eq!(saved.version, 2);
        assert_eq!(saved.title, "Shift notes");

        let unknown = publish_body(
            draft(3, "Shift notes", false, "ext_shift_records"),
            "pending",
            2,
        );
        let (status, body) = http(addr, post(publish_path, "menu-key-5", &unknown)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "requires-review");
        assert_eq!(body["data"]["reason"], "unknown-impact");
        let saved = reread_published(&store).await.unwrap();
        assert_eq!(saved.version, 2);
        assert!(saved.fields[0].required);

        let (status, body) = http(addr, get_pending("menu-shift-record")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["definition"]["version"], 3);
        assert_eq!(body["data"]["gate"]["outcome"], "requires-review");
        assert_eq!(body["data"]["gate"]["actorId"], "editor-1");

        let high = publish_body(
            draft(3, "Shift notes", true, "core_shift_records"),
            "publish-approved",
            2,
        );
        let (status, body) = http(addr, post(publish_path, "menu-key-6", &high)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "MENU_DEFINITION_CORE_BINDING");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);

        ctx.lock().await.actor_id = None;
        let (status, body) = http(addr, post(publish_path, "menu-key-7", &low)).await;
        assert_eq!(status, 401);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_UNAUTHENTICATED");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);
        ctx.lock().await.actor_id = Some("editor-1".to_owned());

        let mut forged = serde_json::from_str::<Value>(&low).unwrap();
        forged["draft"]["companyId"] = serde_json::json!("company-two");
        let (status, body) =
            http(addr, post(publish_path, "menu-key-8", &forged.to_string())).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_COMPANY_MISMATCH");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);

        let mut claimed = serde_json::from_str::<Value>(&low).unwrap();
        claimed["actorId"] = serde_json::json!("forged-actor");
        let (status, body) =
            http(addr, post(publish_path, "menu-key-9", &claimed.to_string())).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "SUPPLEMENTARY_MENU_REQUEST_INVALID");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);

        assert_eq!(keys.lock().unwrap().len(), 8);
        server.abort();
    }

    fn get_list(suffix: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/agent/supplementary-menus/published{suffix} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nConnection: close\r\n\r\n"
        )
    }

    fn list_definition(id: &str, title: &str, version: i64) -> MenuDefinition {
        let value = serde_json::json!({
            "id": id,
            "companyId": "company",
            "title": title,
            "version": version,
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true,
                 "extensionField": "shift.note"}
            ]
        });
        let mut definition =
            parse_menu_definition(&value, &context().approved_extension_fields).unwrap();
        definition.state = MenuDefinitionState::Published;
        definition
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_list_published_projects_summaries_scoped_by_cursor() {
        let store = Arc::new(tokio::sync::Mutex::new(Fake {
            published: None,
            published_gate: None,
            pending: None,
            draft: None,
            published_list: vec![
                list_definition("menu-b", "B record", 2),
                list_definition("menu-a", "A record", 1),
                list_definition("menu-c", "C record", 3),
            ],
            ..Default::default()
        }));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_review_backend(store, ctx, keys).await;

        let (status, body) = http(addr, get_list("")).await;
        assert_eq!(status, 200);
        let items = body["data"]["items"].as_array().unwrap();
        let ids: Vec<&str> = items
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["menu-a", "menu-b", "menu-c"]);
        assert_eq!(items[0]["title"], "A record");
        assert_eq!(items[0]["version"], 1);
        for item in items {
            assert!(item.get("companyId").is_none());
            assert!(item.get("fields").is_none());
            assert!(item.get("storage").is_none());
            assert!(item.get("state").is_none());
        }
        assert!(body["data"]["nextCursor"].is_null());

        let cursor = crate::supplementary_menu::application_supplementary_menu::encode_menu_cursor("menu-a");
        let (status, body) = http(addr, get_list(&format!("?cursor={cursor}"))).await;
        assert_eq!(status, 200);
        let ids: Vec<&str> = body["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["menu-b", "menu-c"]);

        let (status, body) = http(addr, get_list("?foo=1")).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "SUPPLEMENTARY_MENU_REQUEST_INVALID");

        let (status, _) = http(addr, get_list("?cursor=!!!")).await;
        assert_eq!(status, 422);

        let (status, _) = http(addr, get_list(&format!("?cursor={cursor}&cursor={cursor}"))).await;
        assert_eq!(status, 422);
        server.abort();
    }

    fn get_published(menu_id: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/agent/supplementary-menus/{menu_id}/published HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nConnection: close\r\n\r\n"
        )
    }

    fn get_published_workspace(menu_id: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/agent/supplementary-menus/{menu_id}/published/workspace HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nConnection: close\r\n\r\n"
        )
    }

    fn get_workspace_preview(menu_id: &str, version: i64) -> String {
        format!(
            "GET /api/v1/holdings/acme/agent/supplementary-menus/{menu_id}/workspace-preview?version={version} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nConnection: close\r\n\r\n"
        )
    }

    fn review_body(decision: &str, version_in_use: i64) -> String {
        serde_json::json!({"decision": decision, "versionInUse": version_in_use}).to_string()
    }

    fn review_path(menu_id: &str) -> String {
        format!(
            "/api/v1/holdings/acme/agent/supplementary-menus/{menu_id}/pending-review/decisions"
        )
    }

    fn seeded_definition(version: i64, title: &str, published: bool) -> MenuDefinition {
        let mut definition = parse_menu_definition(
            &draft(version, title, true, "ext_shift_records"),
            &context().approved_extension_fields,
        )
        .unwrap();
        if published {
            definition.state = MenuDefinitionState::Published;
        }
        definition
    }

    async fn seed_low_pending(store: &Arc<tokio::sync::Mutex<Fake>>) {
        let published = seeded_definition(2, "Shift notes", true);
        let pending = seeded_definition(3, "Shift notes v3", false);
        let assessment = classify_menu_impact(&published, &pending);
        let record =
            assessment
                .clone()
                .decide(MenuHumanDecision::Pending, Some("editor-1".to_owned()), 2);
        let gate = gate_menu_publish(&assessment, &record, true);
        let mut store = store.lock().await;
        store.published = Some(published);
        store.pending = Some((pending, gate));
    }

    fn authored_pending(
        definition: MenuDefinition,
        assessment: MenuImpactAssessment,
        author: &str,
    ) -> (MenuDefinition, MenuPublishGate) {
        let gate = MenuPublishGate {
            assessment,
            decision: MenuHumanDecision::Pending,
            actor_id: Some(author.to_owned()),
            has_publish_permission: true,
            version_in_use: 0,
            outcome: MenuPublishOutcome::RequiresReview,
            reason: MenuPublishGateReason::AwaitingDecision,
        };
        (definition, gate)
    }

    async fn seed_authored_pending(
        store: &Arc<tokio::sync::Mutex<Fake>>,
        pending: (MenuDefinition, MenuPublishGate),
    ) {
        store.lock().await.pending = Some(pending);
    }

    async fn serve_review_backend(
        store: Arc<tokio::sync::Mutex<Fake>>,
        ctx: Arc<tokio::sync::Mutex<MenuPublishContext>>,
        keys: Arc<Mutex<Vec<String>>>,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let backend: Arc<dyn SupplementaryMenuHttpBackend> = Arc::new(Backend {
            store,
            context: ctx,
            keys,
        });
        let router = supplementary_menu_http_router(vec![SupplementaryMenuHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    #[test]
    fn parse_review_rejects_claims_and_nonterminal_decisions() {
        let base = serde_json::json!({"decision": "publish-approved", "versionInUse": 2});
        assert!(parse_review_decision_input(&base).is_ok());
        assert!(
            parse_review_decision_input(
                &serde_json::json!({"decision": "publish-denied", "versionInUse": 2})
            )
            .is_ok()
        );
        for field in [
            "actorId",
            "companyId",
            "hasPublishPermission",
            "approverRoles",
            "organizationApprover",
            "authorId",
        ] {
            let mut claimed = base.clone();
            claimed[field] = serde_json::json!("forged");
            assert!(parse_review_decision_input(&claimed).is_err(), "{field}");
        }
        for decision in ["pending", "sent-for-review", "approve-please"] {
            let body = serde_json::json!({"decision": decision, "versionInUse": 2});
            assert!(parse_review_decision_input(&body).is_err(), "{decision}");
        }
        assert!(
            parse_review_decision_input(&serde_json::json!({"decision": "publish-approved"}))
                .is_err()
        );
        assert!(
            parse_review_decision_input(
                &serde_json::json!({"decision": "publish-approved", "versionInUse": -1})
            )
            .is_err()
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_review_and_published_flow_scoped_and_fail_closed() {
        let store = Arc::new(tokio::sync::Mutex::new(Fake {
            published: None,
            published_gate: None,
            pending: None,
            draft: None,
            ..Default::default()
        }));
        seed_low_pending(&store).await;
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_review_backend(store.clone(), ctx.clone(), keys.clone()).await;
        let path = review_path("menu-shift-record");

        let (status, body) = http(addr, get_published("menu-shift-record")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["definition"]["version"], 2);
        assert_eq!(body["data"]["definition"]["state"], "published");

        let (status, body) = http(addr, get_published("menu-missing")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MENU_PUBLISHED_NOT_FOUND");

        let (status, body) = http(
            addr,
            post(&path, "review-key-1", &review_body("publish-approved", 99)),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "denied");
        assert_eq!(body["data"]["reason"], "identity-mismatch");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);

        ctx.lock().await.has_publish_permission = false;
        let (status, body) = http(
            addr,
            post(&path, "review-key-2", &review_body("publish-approved", 2)),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "denied");
        assert_eq!(body["data"]["reason"], "missing-publish-permission");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);
        ctx.lock().await.has_publish_permission = true;

        ctx.lock().await.actor_id = None;
        let (status, body) = http(
            addr,
            post(&path, "review-key-3", &review_body("publish-approved", 2)),
        )
        .await;
        assert_eq!(status, 401);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_UNAUTHENTICATED");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);
        ctx.lock().await.actor_id = Some("editor-1".to_owned());

        let (status, body) = http(
            addr,
            post(&path, "review-key-4", &review_body("publish-denied", 2)),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "denied");
        assert_eq!(body["data"]["reason"], "publish-denied");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);
        let (status, body) = http(addr, get_pending("menu-shift-record")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["gate"]["outcome"], "denied");
        assert_eq!(body["data"]["gate"]["reason"], "publish-denied");
        assert_eq!(body["data"]["gate"]["decision"], "publish-denied");
        assert_eq!(body["data"]["gate"]["actorId"], "editor-1");
        assert_eq!(body["data"]["definition"]["version"], 3);

        let (status, body) = http(
            addr,
            post(&path, "review-key-5", &review_body("publish-approved", 2)),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "denied");
        assert_eq!(body["data"]["reason"], "publish-denied");
        assert_eq!(body["data"]["decision"], "publish-denied");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);

        let (status, body) = http(addr, get_pending("menu-shift-record")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["gate"]["decision"], "publish-denied");

        ctx.lock().await.company_id = "company-two".to_owned();
        let (status, body) = http(addr, get_published("menu-shift-record")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MENU_PUBLISHED_NOT_FOUND");
        let (status, body) = http(
            addr,
            post(&path, "review-key-6", &review_body("publish-approved", 3)),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_PENDING_NOT_FOUND");
        ctx.lock().await.company_id = "company".to_owned();

        let binding = keys.lock().unwrap();
        let recorded: Vec<&str> = binding.iter().map(String::as_str).collect();
        assert_eq!(
            recorded,
            [
                "review-key-1",
                "review-key-2",
                "review-key-3",
                "review-key-4",
                "review-key-5",
                "review-key-6"
            ]
        );
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_review_fails_closed_on_tampered_or_unapproved_pending() {
        let store = Arc::new(tokio::sync::Mutex::new(Fake {
            published: None,
            published_gate: None,
            pending: None,
            draft: None,
            ..Default::default()
        }));
        seed_low_pending(&store).await;
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_review_backend(store.clone(), ctx.clone(), keys.clone()).await;
        let path = review_path("menu-shift-record");

        {
            let mut store = store.lock().await;
            store.pending.as_mut().unwrap().1.assessment.content_hash = "0".repeat(64);
        }
        let (status, body) = http(
            addr,
            post(&path, "review-key-t1", &review_body("publish-approved", 2)),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(
            body["error"]["code"],
            "MENU_PUBLISH_STORED_ASSESSMENT_MISMATCH"
        );
        assert_eq!(reread_published(&store).await.unwrap().version, 2);

        seed_low_pending(&store).await;
        {
            let mut store = store.lock().await;
            store.pending.as_mut().unwrap().0.fields[0].extension_field = "shift.other".to_owned();
        }
        let (status, body) = http(
            addr,
            post(&path, "review-key-t2", &review_body("publish-approved", 2)),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_review_completes_pure_unknown_after_first_approval_lands_pending() {
        let store = Arc::new(tokio::sync::Mutex::new(Fake {
            published: None,
            published_gate: None,
            pending: None,
            draft: None,
            ..Default::default()
        }));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let initial_definition = seeded_definition(1, "Shift record", false);
        seed_authored_pending(
            &store,
            authored_pending(
                initial_definition.clone(),
                MenuImpactAssessment::initial(&initial_definition),
                "author-1",
            ),
        )
        .await;
        let (addr, server) = serve_review_backend(store.clone(), ctx.clone(), keys.clone()).await;
        let initial_path = "/api/v1/holdings/acme/agent/supplementary-menus/publish-initial";
        let publish_path = "/api/v1/holdings/acme/agent/supplementary-menus/publish";
        let path = review_path("menu-shift-record");

        let initial = publish_body(
            draft(1, "Shift record", true, "ext_shift_records"),
            "publish-approved",
            0,
        );
        let (status, body) = http(addr, post(initial_path, "unknown-key-1", &initial)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "allowed");
        assert_eq!(reread_published(&store).await.unwrap().version, 1);

        let low = publish_body(
            draft(2, "Shift notes", true, "ext_shift_records"),
            "publish-approved",
            1,
        );
        let (status, body) = http(addr, post(publish_path, "unknown-key-2", &low)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "allowed");
        assert_eq!(body["data"]["assessment"]["impact"]["level"], "low");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);

        let unknown = publish_body(
            draft(3, "Shift notes", false, "ext_shift_records"),
            "pending",
            2,
        );
        let (status, body) = http(addr, post(publish_path, "unknown-key-3", &unknown)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "requires-review");
        assert_eq!(body["data"]["reason"], "unknown-impact");
        assert_eq!(body["data"]["assessment"]["impact"]["level"], "unknown");
        assert_eq!(body["data"]["decision"], "pending");
        let saved = reread_published(&store).await.unwrap();
        assert_eq!(saved.version, 2);
        assert!(saved.fields[0].required);

        let (status, body) = http(addr, get_pending("menu-shift-record")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["definition"]["version"], 3);
        assert_eq!(body["data"]["gate"]["outcome"], "requires-review");
        assert_eq!(body["data"]["gate"]["reason"], "unknown-impact");
        assert_eq!(
            body["data"]["gate"]["assessment"]["impact"]["level"],
            "unknown"
        );
        assert_eq!(body["data"]["gate"]["decision"], "pending");
        assert_eq!(body["data"]["gate"]["actorId"], "editor-1");

        ctx.lock().await.actor_id = Some("approver-1".to_owned());
        let (status, body) = http(
            addr,
            post(&path, "unknown-key-4", &review_body("publish-approved", 2)),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "allowed");
        assert_eq!(body["data"]["reason"], "approved-to-publish");
        assert_eq!(body["data"]["assessment"]["impact"]["level"], "unknown");
        assert_eq!(body["data"]["decision"], "publish-approved");
        assert_eq!(body["data"]["actorId"], "approver-1");
        assert_eq!(body["data"]["versionInUse"], 2);
        let saved = reread_published(&store).await.unwrap();
        assert_eq!(saved.version, 3);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(saved.title, "Shift notes");
        assert!(!saved.fields[0].required);

        let (status, body) = http(addr, get_pending("menu-shift-record")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_PENDING_NOT_FOUND");
        let (status, body) = http(addr, get_published("menu-shift-record")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["definition"]["version"], 3);

        let binding = keys.lock().unwrap();
        let recorded: Vec<&str> = binding.iter().map(String::as_str).collect();
        assert_eq!(
            recorded,
            [
                "unknown-key-1",
                "unknown-key-2",
                "unknown-key-3",
                "unknown-key-4"
            ]
        );
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_initial_publish_rejects_forged_context_author_without_stored_binding() {
        let store = Arc::new(tokio::sync::Mutex::new(Fake::default()));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_review_backend(store.clone(), ctx.clone(), keys.clone()).await;
        let path = "/api/v1/holdings/acme/agent/supplementary-menus/publish-initial";
        let body = publish_body(
            draft(1, "Shift record", true, "ext_shift_records"),
            "publish-approved",
            0,
        );
        let (status, body) = http(addr, post(path, "forged-author-key-1", &body)).await;
        assert_eq!(status, 403);
        assert_eq!(
            body["error"]["code"],
            "MENU_PUBLISH_INITIAL_SELF_APPROVAL_DENIED"
        );
        assert!(reread_published(&store).await.is_none());
        let denied_gates = store.lock().await.denied_gates.clone();
        assert_eq!(denied_gates.len(), 1);
        assert_eq!(
            denied_gates[0].reason,
            MenuPublishGateReason::SelfApprovalDenied
        );
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_publish_rejects_forged_context_author_without_stored_binding() {
        let store = Arc::new(tokio::sync::Mutex::new(Fake {
            published: Some(seeded_definition(1, "Shift record", true)),
            ..Default::default()
        }));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_review_backend(store.clone(), ctx.clone(), keys.clone()).await;
        let path = "/api/v1/holdings/acme/agent/supplementary-menus/publish";
        let body = publish_body(
            draft(2, "Shift record", false, "ext_shift_records"),
            "publish-approved",
            1,
        );
        let (status, body) = http(addr, post(path, "forged-author-key-2", &body)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "denied");
        assert_eq!(body["data"]["reason"], "self-approval-denied");
        assert_eq!(reread_published(&store).await.unwrap().version, 1);
        let locked = store.lock().await;
        assert!(locked.pending.is_none());
        assert_eq!(locked.denied_gates.len(), 1);
        assert_eq!(
            locked.denied_gates[0].reason,
            MenuPublishGateReason::SelfApprovalDenied
        );
        server.abort();
    }

    fn submission_context() -> MenuSubmissionContext {
        MenuSubmissionContext {
            actor_id: Some("editor-1".to_owned()),
            company_id: "company".to_owned(),
            approved_extension_fields: context().approved_extension_fields,
            actor_roles: ["managers".to_owned()].into_iter().collect(),
            authorized_fields: ["note".to_owned()].into_iter().collect(),
            money_write: false,
            write_all_records: false,
            branch_id: None,
            department_id: None,
        }
    }

    fn submission_input(expected_version: i64, values: Value) -> MenuSubmissionHttpInput {
        MenuSubmissionHttpInput {
            expected_version,
            values,
        }
    }

    fn submission_body(expected_version: i64, values: Value) -> String {
        serde_json::json!({"expectedVersion": expected_version, "values": values}).to_string()
    }

    fn submission_path(menu_id: &str) -> String {
        format!("/api/v1/holdings/acme/agent/supplementary-menus/{menu_id}/submissions")
    }

    fn seeded_store() -> Fake {
        Fake {
            published: Some(seeded_definition(1, "Shift record", true)),
            published_gate: None,
            pending: None,
            draft: None,
            ..Default::default()
        }
    }

    #[test]
    fn parse_submission_rejects_client_claims() {
        let base = serde_json::json!({"expectedVersion": 1, "values": {"note": "x"}});
        assert!(parse_submission_input(&base).is_ok());
        for field in [
            "actorId",
            "companyId",
            "actorRoles",
            "authorizedFields",
            "approvedExtensionFields",
            "collection",
            "extensionValues",
            "menuId",
            "moneyWrite",
        ] {
            let mut claimed = base.clone();
            claimed[field] = serde_json::json!("forged");
            assert!(parse_submission_input(&claimed).is_err(), "{field}");
        }
        assert!(parse_submission_input(&serde_json::json!({"values": {"note": "x"}})).is_err());
        assert!(parse_submission_input(&serde_json::json!({"expectedVersion": 1})).is_err());
        assert!(
            parse_submission_input(
                &serde_json::json!({"expectedVersion": "1", "values": {"note": "x"}})
            )
            .is_err()
        );
        assert!(
            parse_submission_input(&serde_json::json!({"expectedVersion": 1, "values": "note"}))
                .is_err()
        );
    }

    #[tokio::test]
    async fn validated_submission_http_validates_without_persisting() {
        let mut fake = seeded_store();
        let validated = validated_submission_http(
            &mut fake,
            &submission_context(),
            "menu-shift-record",
            &submission_input(1, serde_json::json!({"note": "Morning shift"})),
        )
        .await
        .unwrap();
        assert_eq!(validated.version, 1);
        assert_eq!(validated.collection, "ext_shift_records");
        assert_eq!(
            validated.extension_values.get("shift.note"),
            Some(
                &crate::supplementary_menu::domain_supplementary_menu::MenuSubmissionValue::Text(
                    "Morning shift".to_owned()
                )
            )
        );
        assert!(fake.pending.is_none());
        assert!(fake.submissions.is_empty());
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
    }

    #[tokio::test]
    async fn submission_http_persists_validated_submission_once() {
        let mut fake = seeded_store();
        let validated = submit_menu_http(
            &mut fake,
            &submission_context(),
            "menu-shift-record",
            &submission_input(1, serde_json::json!({"note": "Morning shift"})),
            "submission-key-1",
        )
        .await
        .unwrap();
        assert_eq!(validated.version, 1);
        assert_eq!(fake.submissions.len(), 1);
        assert_eq!(fake.submissions[0].actor_id, "editor-1");
        assert_eq!(fake.submissions[0].idempotency_key, "submission-key-1");
        assert_eq!(fake.submissions[0].submission, validated);

        let err = submit_menu_http(
            &mut fake,
            &submission_context(),
            "menu-shift-record",
            &submission_input(99, serde_json::json!({"note": "x"})),
            "submission-key-2",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_VERSION_MISMATCH");
        assert_eq!(fake.submissions.len(), 1);

        let err = submit_menu_http(
            &mut fake,
            &submission_context(),
            "menu-shift-record",
            &submission_input(1, serde_json::json!({"note": "x", "extra": "y"})),
            "submission-key-3",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_FIELD_NOT_PERMITTED");
        assert_eq!(fake.submissions.len(), 1);

        let err = submit_menu_http(
            &mut fake,
            &submission_context(),
            "menu-shift-record",
            &submission_input(1, serde_json::json!({"note": "x"})),
            "x",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "COMMAND_KEY_REQUIRED");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        assert_eq!(fake.submissions.len(), 1);

        let mut anonymous = submission_context();
        anonymous.actor_id = None;
        let err = submit_menu_http(
            &mut fake,
            &anonymous,
            "menu-shift-record",
            &submission_input(1, serde_json::json!({"note": "x"})),
            "submission-key-4",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_UNAUTHENTICATED");
        assert_eq!(err.kind, FailureKind::Unauthenticated);
        assert_eq!(fake.submissions.len(), 1);
    }

    #[tokio::test]
    async fn submission_http_denied_without_persistence_port() {
        let mut fake = seeded_store();
        fake.deny_submission = true;
        let err = submit_menu_http(
            &mut fake,
            &submission_context(),
            "menu-shift-record",
            &submission_input(1, serde_json::json!({"note": "Morning shift"})),
            "submission-key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_PERSISTENCE_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Unavailable);
        assert!(fake.submissions.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_submission_persists_and_fails_closed_on_errors() {
        let store = Arc::new(tokio::sync::Mutex::new(seeded_store()));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_review_backend(store.clone(), ctx.clone(), keys.clone()).await;
        let path = submission_path("menu-shift-record");

        let (status, body) = http(
            addr,
            post(
                &path,
                "submission-key-1",
                &submission_body(1, serde_json::json!({"note": "Morning shift"})),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["menuId"], "menu-shift-record");
        assert_eq!(body["data"]["companyId"], "company");
        assert_eq!(body["data"]["version"], 1);
        assert_eq!(body["data"]["collection"], "ext_shift_records");
        assert_eq!(body["data"]["values"]["note"], "Morning shift");
        assert_eq!(
            body["data"]["extensionValues"]["shift.note"],
            "Morning shift"
        );
        {
            let stored = store.lock().await;
            assert_eq!(stored.submissions.len(), 1);
            assert_eq!(stored.submissions[0].actor_id, "editor-1");
            assert_eq!(stored.submissions[0].idempotency_key, "submission-key-1");
            assert_eq!(stored.submissions[0].submission.version, 1);
        }

        let (status, body) = http(
            addr,
            post(
                &path,
                "submission-key-2",
                &submission_body(99, serde_json::json!({"note": "x"})),
            ),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(body["error"]["code"], "MENU_SUBMISSION_VERSION_MISMATCH");

        let (status, body) = http(
            addr,
            post(
                &path,
                "submission-key-3",
                &submission_body(1, serde_json::json!({"note": "x", "extra": "y"})),
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "MENU_SUBMISSION_FIELD_NOT_PERMITTED");

        ctx.lock().await.actor_id = None;
        let (status, body) = http(
            addr,
            post(
                &path,
                "submission-key-4",
                &submission_body(1, serde_json::json!({"note": "x"})),
            ),
        )
        .await;
        assert_eq!(status, 401);
        assert_eq!(body["error"]["code"], "MENU_SUBMISSION_UNAUTHENTICATED");
        ctx.lock().await.actor_id = Some("editor-1".to_owned());

        let mut claimed =
            serde_json::from_str::<Value>(&submission_body(1, serde_json::json!({"note": "x"})))
                .unwrap();
        claimed["actorRoles"] = serde_json::json!(["managers"]);
        let (status, body) =
            http(addr, post(&path, "submission-key-5", &claimed.to_string())).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "SUPPLEMENTARY_MENU_REQUEST_INVALID");
        assert_eq!(store.lock().await.submissions.len(), 1);

        let recorded = keys.lock().unwrap();
        let recorded: Vec<&str> = recorded.iter().map(String::as_str).collect();
        assert_eq!(
            recorded,
            [
                "submission-key-1",
                "submission-key-2",
                "submission-key-3",
                "submission-key-4"
            ]
        );
        server.abort();
    }

    #[test]
    fn parse_read_version_accepts_only_version() {
        assert_eq!(parse_read_version(Some("version=1")).unwrap(), 1);
        assert_eq!(parse_read_version(Some("version=42")).unwrap(), 42);
        for raw in [
            None,
            Some(""),
            Some("version="),
            Some("version=0"),
            Some("version=-1"),
            Some("version=x"),
            Some("version=1&version=2"),
            Some("version=1&actorId=forged"),
            Some("actorRoles=managers&version=1"),
            Some("expectedVersion=1"),
        ] {
            assert!(parse_read_version(raw).is_err(), "{raw:?}");
        }
    }

    fn read_context(roles: &[&str], money_read: bool, money_export: bool) -> MenuReadContext {
        MenuReadContext {
            actor_id: Some("editor-1".to_owned()),
            company_id: "company".to_owned(),
            visible_menu_ids: ["menu-shift-record".to_owned()].into_iter().collect(),
            read_all_records: false,
            approved_extension_fields: [
                "shift.note".to_owned(),
                "shift.extra".to_owned(),
                "shift.amount".to_owned(),
            ]
            .into_iter()
            .collect(),
            actor_roles: roles.iter().map(|role| role.to_string()).collect(),
            read_authorized_fields: ["note".to_owned(), "amount".to_owned()]
                .into_iter()
                .collect(),
            export_authorized_fields: ["note".to_owned(), "amount".to_owned()]
                .into_iter()
                .collect(),
            money_read,
            money_export,
            branch_id: None,
            department_id: None,
        }
    }

    fn read_store() -> Fake {
        use crate::supplementary_menu::domain_supplementary_menu::{MenuField, MenuFieldKind};
        let mut definition = seeded_definition(1, "Shift record", true);
        definition.fields.push(MenuField {
            name: "amount".to_owned(),
            label: "Amount".to_owned(),
            kind: MenuFieldKind::Money,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: vec!["auditors".to_owned()],
            export_audience: vec!["directors".to_owned()],
            extension_field: "shift.amount".to_owned(),
        });
        let mut fake = seeded_store();
        fake.published = Some(definition);
        fake.stored = vec![StoredMenuSubmission {
            id: 7,
            version: 1,
            actor_id: "editor-1".to_owned(),
            branch_id: None,
            department_id: None,
            values: [
                ("note".to_owned(), serde_json::json!("Morning shift")),
                ("amount".to_owned(), serde_json::json!(1250)),
            ]
            .into_iter()
            .collect(),
        }];
        fake
    }

    #[tokio::test]
    async fn read_and_export_http_filter_money_and_audiences() {
        let mut fake = read_store();
        let auditor = read_context(&["auditors"], true, true);
        let rows = read_menu_submissions_http(&mut fake, &auditor, "menu-shift-record", 1)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, 7);
        assert_eq!(rows[0].values.len(), 2);
        let exported = export_menu_submissions_http(&mut fake, &auditor, "menu-shift-record", 1)
            .await
            .unwrap();
        assert_eq!(exported[0].values.len(), 1);
        assert!(!exported[0].values.contains_key("amount"));
        let director = read_context(&["directors"], true, true);
        let exported = export_menu_submissions_http(&mut fake, &director, "menu-shift-record", 1)
            .await
            .unwrap();
        assert_eq!(exported[0].values.len(), 2);
        let mut anonymous = read_context(&["auditors"], true, true);
        anonymous.actor_id = None;
        let err = read_menu_submissions_http(&mut fake, &anonymous, "menu-shift-record", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_UNAUTHENTICATED");
        assert_eq!(err.kind, FailureKind::Unauthenticated);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_submission_reads_require_version_and_return_visible_values() {
        let mut seeded = seeded_store();
        seeded.stored = vec![StoredMenuSubmission {
            id: 7,
            version: 1,
            actor_id: "editor-1".to_owned(),
            branch_id: None,
            department_id: None,
            values: [("note".to_owned(), serde_json::json!("Morning shift"))]
                .into_iter()
                .collect(),
        }];
        let store = Arc::new(tokio::sync::Mutex::new(seeded));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_review_backend(store.clone(), ctx.clone(), keys.clone()).await;
        let path = submission_path("menu-shift-record");
        let get = |suffix: &str| {
            format!(
                "GET {path}{suffix} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nConnection: close\r\n\r\n"
            )
        };
        let (status, body) = http(addr, get("?version=1")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["items"][0]["values"]["note"], "Morning shift");
        assert_eq!(body["data"]["items"][0]["actorId"], "editor-1");
        let (status, body) = http(addr, get("/export?version=1")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["items"][0]["values"]["note"], "Morning shift");
        for suffix in [
            "",
            "?version=0",
            "?version=1&actorId=forged",
            "?actorRoles=managers",
        ] {
            let (status, body) = http(addr, get(suffix)).await;
            assert_eq!(status, 422, "{suffix}");
            assert_eq!(body["error"]["code"], "SUPPLEMENTARY_MENU_REQUEST_INVALID");
        }
        ctx.lock().await.actor_id = None;
        let (status, body) = http(addr, get("?version=1")).await;
        assert_eq!(status, 401);
        assert_eq!(body["error"]["code"], "MENU_SUBMISSION_UNAUTHENTICATED");
        server.abort();
    }

    #[tokio::test]
    async fn published_http_hides_menu_without_visibility_grant() {
        let mut fake = seeded_store();
        let mut denied = context();
        denied.visible_menu_ids.clear();
        let found = published_http(&mut fake, &denied, "menu-shift-record")
            .await
            .unwrap();
        assert!(found.is_none());
        let mut allowed = context();
        allowed.has_publish_permission = false;
        let found = published_http(&mut fake, &allowed, "menu-shift-record")
            .await
            .unwrap();
        assert_eq!(found.unwrap().version, 1);
    }

    #[tokio::test]
    async fn published_http_hides_foreign_company_menu_with_concrete_grant() {
        let mut fake = seeded_store();
        fake.published.as_mut().unwrap().company_id = "other-company".to_owned();
        let context = context();
        assert!(context.visible_menu_ids.contains("menu-shift-record"));
        let found = published_http(&mut fake, &context, "menu-shift-record")
            .await
            .unwrap();
        assert!(found.is_none());
    }

    fn workspace_document() -> WorkspaceDocument {
        let mut node = DocumentNode {
            id: "node-note".to_owned(),
            component: "menu_field_value".to_owned(),
            field: Some("note".to_owned()),
            label: Some("Note".to_owned()),
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        };
        node.props
            .insert("field".to_owned(), NodePropValue::Text("note".to_owned()));
        node.props
            .insert("label".to_owned(), NodePropValue::Text("Note".to_owned()));
        node.props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![node],
            }],
        }
    }

    fn workspace_input() -> WorkspaceProjectionInput {
        WorkspaceProjectionInput {
            company_id: "company".to_owned(),
            expected_menu_version: 1,
            expected_document_version: 1,
            approved_extension_fields: context().approved_extension_fields.clone(),
            actor_roles: ["managers".to_owned()].into_iter().collect(),
            authorized_fields: ["note".to_owned()].into_iter().collect(),
            money_allowed: false,
            actor_id: Some("editor-1".to_owned()),
            read_all_records: false,
            branch_id: None,
            department_id: None,
            record_actor_id: "editor-1".to_owned(),
            record_branch_id: None,
            record_department_id: None,
            record_version: 1,
            stored_values: BTreeMap::from([(
                "note".to_owned(),
                serde_json::json!("Morning shift"),
            )]),
        }
    }

    fn workspace_store() -> Fake {
        Fake {
            workspace_document: Some(workspace_document()),
            workspace_input: Some(workspace_input()),
            ..seeded_store()
        }
    }

    fn draft_workspace_document() -> WorkspaceDocument {
        let mut document = workspace_document();
        document.state = MenuDefinitionState::Draft;
        document
    }

    fn preview_input() -> WorkspacePreviewInput {
        WorkspacePreviewInput {
            company_id: "company".to_owned(),
            expected_menu_version: 1,
            expected_document_version: 1,
            approved_extension_fields: context().approved_extension_fields.clone(),
            actor_roles: ["managers".to_owned()].into_iter().collect(),
            authorized_fields: ["note".to_owned()].into_iter().collect(),
            money_allowed: false,
        }
    }

    fn preview_projected() -> ProjectedSchema {
        use crate::supplementary_menu::schema_projection::{FieldAccess, project_schema};
        let definition = seeded_definition(1, "Shift record", true);
        let approved = crate::supplementary_menu::domain_supplementary_menu::ApprovedFields::new(
            context().approved_extension_fields.iter().cloned(),
        );
        let access = BTreeMap::from([(
            "note".to_owned(),
            FieldAccess {
                locked: false,
                readable: true,
            },
        )]);
        project_schema(&definition, &approved, &access, false).unwrap()
    }

    fn preview_store() -> Fake {
        let mut fake = workspace_store();
        fake.workspace_document = Some(draft_workspace_document());
        fake.preview_projected = Some(preview_projected());
        fake.preview_input = Some(preview_input());
        fake
    }

    #[tokio::test]
    async fn published_workspace_http_projects_visible_published_menu() {
        let mut fake = workspace_store();
        let found = published_workspace_http(
            &mut fake,
            &context(),
            "menu-shift-record",
            &workspace_document(),
            &workspace_input(),
            "page-main",
        )
        .await
        .unwrap();
        let workspace = found.unwrap();
        assert_eq!(workspace.menu_version, 1);
        assert_eq!(workspace.page_id, "page-main");
        assert_eq!(workspace.document.pages.len(), 1);
        assert_eq!(workspace.document.pages[0].id, "page-main");
    }

    #[tokio::test]
    async fn published_workspace_http_hides_revision_without_field_read_access() {
        let mut fake = workspace_store();
        let mut input = workspace_input();
        input.authorized_fields.clear();
        let found = published_workspace_http(
            &mut fake,
            &context(),
            "menu-shift-record",
            &workspace_document(),
            &input,
            "page-main",
        )
        .await
        .unwrap();
        assert!(found.is_none());
    }

    #[tokio::test]
    async fn published_workspace_http_denies_unpublished_foreign_and_invisible() {
        let mut draft_fake = workspace_store();
        draft_fake.published = Some(seeded_definition(1, "Shift record", false));
        let found = published_workspace_http(
            &mut draft_fake,
            &context(),
            "menu-shift-record",
            &workspace_document(),
            &workspace_input(),
            "page-main",
        )
        .await
        .unwrap();
        assert!(found.is_none());
        let mut foreign_fake = workspace_store();
        foreign_fake.published.as_mut().unwrap().company_id = "other-company".to_owned();
        let found = published_workspace_http(
            &mut foreign_fake,
            &context(),
            "menu-shift-record",
            &workspace_document(),
            &workspace_input(),
            "page-main",
        )
        .await
        .unwrap();
        assert!(found.is_none());
        let mut fake = workspace_store();
        let mut denied = context();
        denied.visible_menu_ids.clear();
        let found = published_workspace_http(
            &mut fake,
            &denied,
            "menu-shift-record",
            &workspace_document(),
            &workspace_input(),
            "page-main",
        )
        .await
        .unwrap();
        assert!(found.is_none());
        let mut anonymous = context();
        anonymous.actor_id = None;
        let error = published_workspace_http(
            &mut fake,
            &anonymous,
            "menu-shift-record",
            &workspace_document(),
            &workspace_input(),
            "page-main",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_UNAUTHENTICATED");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_published_workspace_scoped_and_fail_closed() {
        let store = Arc::new(tokio::sync::Mutex::new(workspace_store()));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_review_backend(store.clone(), ctx.clone(), keys.clone()).await;

        let (status, body) = http(addr, get_published_workspace("menu-shift-record")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["menuVersion"], 1);
        assert_eq!(body["data"]["pageId"], "page-main");
        assert_eq!(body["data"]["document"]["pages"][0]["id"], "page-main");
        assert!(body.to_string().contains("Morning shift"));

        let (status, body) = http(addr, get_published_workspace("menu-missing")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MENU_PUBLISHED_NOT_FOUND");

        store.lock().await.published.as_mut().unwrap().state = MenuDefinitionState::Draft;
        let (status, body) = http(addr, get_published_workspace("menu-shift-record")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MENU_PUBLISHED_NOT_FOUND");
        store.lock().await.published.as_mut().unwrap().state = MenuDefinitionState::Published;

        ctx.lock().await.actor_id = None;
        let (status, body) = http(addr, get_published_workspace("menu-shift-record")).await;
        assert_eq!(status, 401);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_UNAUTHENTICATED");
        server.abort();
    }

    #[tokio::test]
    async fn workspace_preview_http_projects_draft_with_synthetic_only() {
        let mut fake = preview_store();
        let found = workspace_preview_http(
            &mut fake,
            &context(),
            "menu-shift-record",
            &draft_workspace_document(),
            &preview_projected(),
            &preview_input(),
        )
        .await
        .unwrap();
        let view = found.unwrap();
        assert_eq!(view.id, "workspace-shift");
        assert_eq!(view.version, 1);
        assert_eq!(view.pages.len(), 1);
        assert_eq!(view.pages[0].id, "page-main");
        let wire = serde_json::to_string(&view).unwrap();
        assert!(wire.contains("synthetic note 1"), "{wire}");
        assert!(!wire.contains("Morning shift"), "{wire}");
    }

    #[tokio::test]
    async fn workspace_preview_http_denies_without_permission_foreign_and_anonymous() {
        let mut fake = preview_store();
        let mut denied = context();
        denied.has_publish_permission = false;
        let found = workspace_preview_http(
            &mut fake,
            &denied,
            "menu-shift-record",
            &draft_workspace_document(),
            &preview_projected(),
            &preview_input(),
        )
        .await
        .unwrap();
        assert!(found.is_none());
        let mut foreign_fake = preview_store();
        foreign_fake.published.as_mut().unwrap().company_id = "other-company".to_owned();
        let found = workspace_preview_http(
            &mut foreign_fake,
            &context(),
            "menu-shift-record",
            &draft_workspace_document(),
            &preview_projected(),
            &preview_input(),
        )
        .await
        .unwrap();
        assert!(found.is_none());
        let mut anonymous = context();
        anonymous.actor_id = None;
        let error = workspace_preview_http(
            &mut fake,
            &anonymous,
            "menu-shift-record",
            &draft_workspace_document(),
            &preview_projected(),
            &preview_input(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_UNAUTHENTICATED");
    }

    #[tokio::test]
    async fn workspace_preview_http_rejects_revoked_field_and_published_document() {
        let mut fake = preview_store();
        let mut input = preview_input();
        input.authorized_fields.clear();
        let error = workspace_preview_http(
            &mut fake,
            &context(),
            "menu-shift-record",
            &draft_workspace_document(),
            &preview_projected(),
            &input,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PREVIEW_FIELD_NOT_PERMITTED");
        assert!(!error.message.contains("synthetic"), "{}", error.message);
        let error = workspace_preview_http(
            &mut fake,
            &context(),
            "menu-shift-record",
            &workspace_document(),
            &preview_projected(),
            &preview_input(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PREVIEW_DOCUMENT_NOT_DRAFT");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_workspace_preview_scoped_and_fail_closed() {
        let store = Arc::new(tokio::sync::Mutex::new(preview_store()));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_review_backend(store.clone(), ctx.clone(), keys.clone()).await;

        let (status, body) = http(addr, get_workspace_preview("menu-shift-record", 1)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["id"], "workspace-shift");
        assert_eq!(body["data"]["pages"][0]["id"], "page-main");
        assert!(body.to_string().contains("synthetic note 1"));
        assert!(!body.to_string().contains("Morning shift"));

        let (status, body) = http(addr, get_workspace_preview("menu-missing", 1)).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MENU_WORKSPACE_PREVIEW_NOT_FOUND");

        ctx.lock().await.has_publish_permission = false;
        let (status, body) = http(addr, get_workspace_preview("menu-shift-record", 1)).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MENU_WORKSPACE_PREVIEW_NOT_FOUND");
        ctx.lock().await.has_publish_permission = true;

        ctx.lock().await.actor_id = None;
        let (status, body) = http(addr, get_workspace_preview("menu-shift-record", 1)).await;
        assert_eq!(status, 401);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_UNAUTHENTICATED");
        server.abort();
    }

    #[tokio::test]
    async fn wildcard_visible_grant_admits_concrete_menu_id() {
        let mut fake = seeded_store();
        let mut wildcard = context();
        wildcard.visible_menu_ids = ["*".to_owned()].into_iter().collect();
        let found = published_http(&mut fake, &wildcard, "menu-shift-record")
            .await
            .unwrap();
        assert_eq!(found.unwrap().version, 1);
        let next_draft = parse_menu_definition(
            &draft(2, "Shift record", true, "ext_shift_records"),
            &wildcard.approved_extension_fields,
        )
        .unwrap();
        let impact = permission_impact_http(&mut fake, &wildcard, "menu-shift-record", &next_draft)
            .await
            .unwrap();
        assert_eq!(impact.menu_id, "menu-shift-record");
        let mut list_fake = Fake {
            published_list: vec![
                list_definition("menu-a", "A record", 1),
                list_definition("menu-b", "B record", 2),
                list_definition("menu-c", "C record", 3),
            ],
            ..Default::default()
        };
        let definitions = list_published_http(&mut list_fake, &wildcard, None, 100)
            .await
            .unwrap();
        let ids: Vec<&str> = definitions.iter().map(|value| value.id.as_str()).collect();
        assert_eq!(ids, vec!["menu-a", "menu-b", "menu-c"]);
        let mut read_fake = read_store();
        let mut reader = read_context(&["auditors"], true, true);
        reader.visible_menu_ids = ["*".to_owned()].into_iter().collect();
        let rows = read_menu_submissions_http(&mut read_fake, &reader, "menu-shift-record", 1)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, 7);
    }

    #[tokio::test]
    async fn non_holder_denied_visibility_and_publish_denial_records_audit() {
        let mut fake = seeded_store();
        let mut denied = context();
        denied.visible_menu_ids = ["menu-other".to_owned()].into_iter().collect();
        let found = published_http(&mut fake, &denied, "menu-shift-record")
            .await
            .unwrap();
        assert!(found.is_none());
        let next_draft = parse_menu_definition(
            &draft(2, "Shift record", true, "ext_shift_records"),
            &denied.approved_extension_fields,
        )
        .unwrap();
        let error = permission_impact_http(&mut fake, &denied, "menu-shift-record", &next_draft)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_NOT_VISIBLE");
        assert_eq!(error.kind, FailureKind::NotFound);
        let mut reader = read_context(&["auditors"], true, true);
        reader.visible_menu_ids.clear();
        let mut read_fake = read_store();
        let error = read_menu_submissions_http(&mut read_fake, &reader, "menu-shift-record", 1)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_NOT_VISIBLE");
        let mut publisher = Fake::default();
        let mut wildcard = context();
        wildcard.visible_menu_ids = ["*".to_owned()].into_iter().collect();
        wildcard.has_publish_permission = false;
        let gate = publish_initial_http(
            &mut publisher,
            &wildcard,
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MissingPermission);
        assert_eq!(publisher.denied_gates.len(), 1);
        assert_eq!(
            publisher.denied_gates[0].reason,
            MenuPublishGateReason::MissingPermission
        );
        assert!(publisher.published.is_none());
    }

    #[tokio::test]
    async fn wildcard_visible_grant_leaves_core_binding_and_company_fence_intact() {
        let mut fake = seeded_store();
        fake.published.as_mut().unwrap().company_id = "other-company".to_owned();
        let mut wildcard = context();
        wildcard.visible_menu_ids = ["*".to_owned()].into_iter().collect();
        let found = published_http(&mut fake, &wildcard, "menu-shift-record")
            .await
            .unwrap();
        assert!(found.is_none());
        let mut core = seeded_definition(1, "Shift record", true);
        core.storage.collection = "core_shift_records".to_owned();
        let error =
            validate_menu_definition(&core, &wildcard.approved_extension_fields).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
        let mut core_field = seeded_definition(1, "Shift record", true);
        core_field.fields[0].extension_field = "core.shift.note".to_owned();
        let error =
            validate_menu_definition(&core_field, &wildcard.approved_extension_fields).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
    }

    #[tokio::test]
    async fn read_submissions_concrete_grant_filters_unreadable_fields() {
        let mut fake = read_store();
        let manager = read_context(&["managers"], true, true);
        let rows = read_menu_submissions_http(&mut fake, &manager, "menu-shift-record", 1)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].values.contains_key("note"));
        assert!(!rows[0].values.contains_key("amount"));
    }

    #[tokio::test]
    async fn list_published_http_excludes_invisible_menus() {
        let mut fake = Fake {
            published_list: vec![
                list_definition("menu-a", "A record", 1),
                list_definition("menu-b", "B record", 2),
                list_definition("menu-c", "C record", 3),
            ],
            ..Default::default()
        };
        let mut restricted = context();
        restricted.visible_menu_ids = ["menu-b".to_owned()].into_iter().collect();
        let definitions = list_published_http(&mut fake, &restricted, None, 100)
            .await
            .unwrap();
        let ids: Vec<&str> = definitions.iter().map(|value| value.id.as_str()).collect();
        assert_eq!(ids, vec!["menu-b"]);
    }

    #[tokio::test]
    async fn direct_and_list_deny_rolled_back_and_mismatched_menu() {
        let mut wildcard = context();
        wildcard.visible_menu_ids = ["*".to_owned()].into_iter().collect();
        let mut rolled_back = seeded_store();
        rolled_back.published.as_mut().unwrap().state = MenuDefinitionState::Disabled;
        let found = published_http(&mut rolled_back, &wildcard, "menu-shift-record")
            .await
            .unwrap();
        assert!(found.is_none());
        let mut mismatched = seeded_store();
        mismatched.raw = true;
        mismatched.published = Some(list_definition("menu-other", "Other record", 1));
        let found = published_http(&mut mismatched, &wildcard, "menu-shift-record")
            .await
            .unwrap();
        assert!(found.is_none());
        let mut workspace = workspace_store();
        workspace.raw = true;
        workspace.published = Some(list_definition("menu-other", "Other record", 1));
        let found = published_workspace_http(
            &mut workspace,
            &wildcard,
            "menu-shift-record",
            &workspace_document(),
            &workspace_input(),
            "page-main",
        )
        .await
        .unwrap();
        assert!(found.is_none());
        let mut rolled = list_definition("menu-a", "A record", 1);
        rolled.state = MenuDefinitionState::Disabled;
        let mut draft = list_definition("menu-c", "C record", 3);
        draft.state = MenuDefinitionState::Draft;
        let mut fake = Fake {
            published_list: vec![rolled, list_definition("menu-b", "B record", 2), draft],
            raw: true,
            ..Default::default()
        };
        let definitions = list_published_http(&mut fake, &wildcard, None, 100)
            .await
            .unwrap();
        let ids: Vec<&str> = definitions.iter().map(|value| value.id.as_str()).collect();
        assert_eq!(ids, vec!["menu-b"]);
        let mut foreign = list_definition("menu-b", "B record", 2);
        foreign.company_id = "other-company".to_owned();
        let mut fake = Fake {
            published_list: vec![foreign],
            raw: true,
            ..Default::default()
        };
        let error = list_published_http(&mut fake, &wildcard, None, 100)
            .await
            .unwrap_err();
        assert_eq!(error.code, "SUPPLEMENTARY_MENU_UNAVAILABLE");
    }

    #[tokio::test]
    async fn read_submissions_drop_denied_records_and_keep_allowed() {
        let mut fake = read_store();
        fake.stored.push(StoredMenuSubmission {
            id: 8,
            version: 1,
            actor_id: "other-1".to_owned(),
            branch_id: None,
            department_id: None,
            values: [("note".to_owned(), serde_json::json!("Other shift"))]
                .into_iter()
                .collect(),
        });
        let own = read_context(&["auditors"], true, true);
        let rows = read_menu_submissions_http(&mut fake, &own, "menu-shift-record", 1)
            .await
            .unwrap();
        let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
        assert_eq!(ids, vec![7]);
        assert!(
            rows.iter()
                .all(|row| row.actor_id.as_deref() == Some("editor-1"))
        );
        let exported = export_menu_submissions_http(&mut fake, &own, "menu-shift-record", 1)
            .await
            .unwrap();
        let ids: Vec<i64> = exported.iter().map(|row| row.id).collect();
        assert_eq!(ids, vec![7]);
        let mut all = read_context(&["auditors"], true, true);
        all.read_all_records = true;
        let rows = read_menu_submissions_http(&mut fake, &all, "menu-shift-record", 1)
            .await
            .unwrap();
        let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
        assert_eq!(ids, vec![7, 8]);
    }

    #[tokio::test]
    async fn read_submissions_same_scope_redacts_actor_id_on_wire() {
        let mut fake = read_store();
        fake.stored[0].branch_id = Some("branch-1".to_owned());
        fake.stored[0].department_id = Some("department-1".to_owned());
        let mut colleague = read_context(&["auditors"], true, true);
        colleague.actor_id = Some("colleague-1".to_owned());
        colleague.branch_id = Some("branch-1".to_owned());
        colleague.department_id = Some("department-1".to_owned());
        let rows = read_menu_submissions_http(&mut fake, &colleague, "menu-shift-record", 1)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].actor_id, None);
        let wire = visible_submissions_json(&rows);
        assert!(wire["data"]["items"][0]["actorId"].is_null());
        assert!(wire["data"]["items"][0].get("actorId").is_some());
        colleague.branch_id = Some("branch-2".to_owned());
        let rows = read_menu_submissions_http(&mut fake, &colleague, "menu-shift-record", 1)
            .await
            .unwrap();
        assert!(rows.is_empty());
        let exported = export_menu_submissions_http(&mut fake, &colleague, "menu-shift-record", 1)
            .await
            .unwrap();
        assert!(exported.is_empty());
    }

    #[tokio::test]
    async fn read_submissions_denied_without_visible_menu() {
        let mut fake = read_store();
        let mut denied = read_context(&["auditors"], true, true);
        denied.visible_menu_ids.clear();
        denied.read_all_records = true;
        let err = read_menu_submissions_http(&mut fake, &denied, "menu-shift-record", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_NOT_VISIBLE");
        assert_eq!(err.kind, FailureKind::NotFound);
        let err = export_menu_submissions_http(&mut fake, &denied, "menu-shift-record", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_NOT_VISIBLE");
        assert_eq!(err.kind, FailureKind::NotFound);
    }

    fn money_draft(version: i64, title: &str) -> Value {
        serde_json::json!({
            "id": "menu-shift-record",
            "companyId": "company",
            "title": title,
            "version": version,
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true,
                 "extensionField": "shift.note"},
                {"name": "amount", "label": "Amount", "kind": "money", "required": false,
                 "extensionField": "shift.amount"}
            ]
        })
    }

    fn publish_context(money_write: bool) -> MenuPublishContext {
        let mut value = context();
        value.money_write = money_write;
        value
            .approved_extension_fields
            .insert("shift.amount".to_owned());
        value
    }

    fn publish_input_for(draft: Value, version_in_use: i64) -> MenuPublishHttpInput {
        MenuPublishHttpInput {
            draft,
            decision: MenuHumanDecision::PublishApproved,
            version_in_use,
        }
    }

    #[tokio::test]
    async fn submission_money_write_requires_money_permission() {
        let mut fake = read_store();
        let mut denied = submission_context();
        denied
            .approved_extension_fields
            .insert("shift.amount".to_owned());
        denied.authorized_fields.insert("amount".to_owned());
        let money = submission_input(
            1,
            serde_json::json!({"note": "Morning shift", "amount": 1250}),
        );
        let err = validated_submission_http(&mut fake, &denied, "menu-shift-record", &money)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        let err = submit_menu_http(
            &mut fake,
            &denied,
            "menu-shift-record",
            &money,
            "money-key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
        assert!(fake.submissions.is_empty());
        let plain = submission_input(1, serde_json::json!({"note": "Morning shift"}));
        submit_menu_http(
            &mut fake,
            &denied,
            "menu-shift-record",
            &plain,
            "money-key-2",
        )
        .await
        .unwrap();
        assert_eq!(fake.submissions.len(), 1);
        let mut allowed = denied.clone();
        allowed.money_write = true;
        let validated = submit_menu_http(
            &mut fake,
            &allowed,
            "menu-shift-record",
            &money,
            "money-key-3",
        )
        .await
        .unwrap();
        assert!(validated.values.contains_key("amount"));
        assert_eq!(fake.submissions.len(), 2);
    }

    #[tokio::test]
    async fn submission_money_default_requires_money_permission() {
        let mut fake = read_store();
        if let Some(definition) = &mut fake.published {
            for field in &mut definition.fields {
                if field.name == "amount" {
                    field.default = Some(serde_json::json!(500));
                }
            }
        }
        let mut denied = submission_context();
        denied
            .approved_extension_fields
            .insert("shift.amount".to_owned());
        denied.authorized_fields.insert("amount".to_owned());
        let plain = submission_input(1, serde_json::json!({"note": "Morning shift"}));
        let err = submit_menu_http(
            &mut fake,
            &denied,
            "menu-shift-record",
            &plain,
            "money-default-key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        assert!(fake.submissions.is_empty());
        let mut allowed = denied.clone();
        allowed.money_write = true;
        let validated = submit_menu_http(
            &mut fake,
            &allowed,
            "menu-shift-record",
            &plain,
            "money-default-key-2",
        )
        .await
        .unwrap();
        assert!(validated.values.contains_key("amount"));
        assert_eq!(fake.submissions.len(), 1);
    }

    #[tokio::test]
    async fn permission_impact_http_computes_allowed_impact_without_persisting() {
        let mut fake = seeded_store();
        fake.stored = vec![StoredMenuSubmission {
            id: 1,
            version: 1,
            actor_id: "editor-1".to_owned(),
            branch_id: None,
            department_id: None,
            values: BTreeMap::from([("note".to_owned(), serde_json::json!("Morning shift"))]),
        }];
        let ctx = context();
        let draft = parse_menu_definition(
            &serde_json::json!({
                "id": "menu-shift-record",
                "companyId": "company",
                "title": "Shift record",
                "version": 2,
                "storage": {"collection": "ext_shift_records"},
                "fields": [
                    {"name": "note", "label": "Note", "kind": "text", "required": true,
                     "audience": ["managers"], "extensionField": "shift.note"}
                ]
            }),
            &ctx.approved_extension_fields,
        )
        .unwrap();
        let impact = permission_impact_http(&mut fake, &ctx, "menu-shift-record", &draft)
            .await
            .unwrap();
        assert_eq!(impact.affected_fields.len(), 1);
        assert_eq!(impact.affected_fields[0].write_lost, vec!["*".to_owned()]);
        assert!(impact.denied_by_change.iter().any(|change| {
            change.field == "note"
                && change.action == crate::supplementary_menu::menu_impact::FieldAccessAction::Write
                && !change.sensitive
        }));
        assert_eq!(impact.records_examined, 1);
        assert_eq!(impact.affected_records, 1);
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
        assert!(fake.pending.is_none());
    }

    #[tokio::test]
    async fn permission_impact_http_denies_money_preview_without_money_write() {
        let mut fake = seeded_store();
        let ctx = publish_context(false);
        let draft = parse_menu_definition(
            &serde_json::json!({
                "id": "menu-shift-record",
                "companyId": "company",
                "title": "Shift record",
                "version": 2,
                "storage": {"collection": "ext_shift_records"},
                "fields": [
                    {"name": "note", "label": "Note", "kind": "text", "required": true,
                     "extensionField": "shift.note"},
                    {"name": "amount", "label": "Amount", "kind": "money", "required": false,
                     "audience": ["managers"], "extensionField": "shift.amount"}
                ]
            }),
            &ctx.approved_extension_fields,
        )
        .unwrap();
        let error = permission_impact_http(&mut fake, &ctx, "menu-shift-record", &draft)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_MONEY_WRITE_DENIED");
        let allowed = publish_context(true);
        let impact = permission_impact_http(&mut fake, &allowed, "menu-shift-record", &draft)
            .await
            .unwrap();
        assert!(
            impact
                .affected_fields
                .iter()
                .any(|field| { field.name == "amount" && field.sensitive && field.added })
        );
        assert!(impact.gained_by_change.iter().any(|change| {
            change.field == "amount"
                && change.sensitive
                && change.action == crate::supplementary_menu::menu_impact::FieldAccessAction::Write
                && change.tags == vec!["managers".to_owned()]
        }));
    }

    #[tokio::test]
    async fn permission_impact_http_invalid_target_fails_closed() {
        let mut fake = seeded_store();
        let ctx = context();
        let draft = parse_menu_definition(
            &draft(2, "Shift record", true, "ext_shift_records"),
            &ctx.approved_extension_fields,
        )
        .unwrap();
        let error = permission_impact_http(&mut fake, &ctx, "menu-other", &draft)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_PERMISSION_IMPACT_INVALID_TARGET");
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
        assert!(fake.pending.is_none());
    }

    #[tokio::test]
    async fn publish_money_write_gates_initial_and_money_affecting_drafts() {
        let mut fake = Fake::default();
        let denied = publish_context(false);
        let gate = publish_initial_http(
            &mut fake,
            &denied,
            &publish_input_for(money_draft(1, "Shift record"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MoneyWriteDenied);
        assert_eq!(fake.denied_gates.len(), 1);
        assert_eq!(
            fake.denied_gates[0].reason,
            MenuPublishGateReason::MoneyWriteDenied
        );
        assert!(fake.published.is_none());
        let allowed = publish_context(true);
        let initial_definition = seeded_definition(1, "Shift record", false);
        fake.pending = Some(authored_pending(
            initial_definition.clone(),
            MenuImpactAssessment::initial(&initial_definition),
            "author-1",
        ));
        let gate = publish_initial_http(
            &mut fake,
            &denied,
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        let gate = publish_http(
            &mut fake,
            &denied,
            &publish_input_for(money_draft(2, "Shift record"), 1),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MoneyWriteDenied);
        assert_eq!(fake.denied_gates.len(), 2);
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
        assert!(fake.pending.is_none());
        let money_definition = parse_menu_definition(
            &money_draft(2, "Shift record"),
            &allowed.approved_extension_fields,
        )
        .unwrap();
        let published_v1 = fake.published.clone().unwrap();
        fake.pending = Some(authored_pending(
            money_definition.clone(),
            classify_menu_impact(&published_v1, &money_definition),
            "author-1",
        ));
        let gate = publish_http(
            &mut fake,
            &allowed,
            &publish_input_for(money_draft(2, "Shift record"), 1),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(fake.published.as_ref().unwrap().version, 2);
        let gate = publish_http(
            &mut fake,
            &denied,
            &publish_input_for(money_draft(3, "Shift notes"), 2),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        let saved = fake.published.as_ref().unwrap();
        assert_eq!(saved.version, 3);
        assert_eq!(saved.title, "Shift notes");
        let mut flipped = money_draft(4, "Shift notes");
        flipped["fields"][1]["kind"] = serde_json::json!("text");
        let gate = publish_http(&mut fake, &denied, &publish_input_for(flipped, 3))
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MoneyWriteDenied);
        assert_eq!(fake.denied_gates.len(), 3);
        assert_eq!(fake.published.as_ref().unwrap().version, 3);
    }

    #[tokio::test]
    async fn publish_initial_requires_trusted_organization_approver_distinct_from_author() {
        let mut fake = Fake::default();
        let mut unrouted = context();
        unrouted.organization_approver = false;
        let gate = publish_initial_http(
            &mut fake,
            &unrouted,
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            gate.reason,
            MenuPublishGateReason::ApprovalRouteNotSatisfied
        );
        assert!(fake.published.is_none());
        let mut self_approved = context();
        self_approved.author_id = Some("editor-1".to_owned());
        let gate = publish_initial_http(
            &mut fake,
            &self_approved,
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert!(fake.published.is_none());
        let mut unknown_author = context();
        unknown_author.author_id = None;
        let gate = publish_initial_http(
            &mut fake,
            &unknown_author,
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert!(fake.published.is_none());
        assert_eq!(fake.denied_gates.len(), 3);
    }

    #[tokio::test]
    async fn publish_initial_trusted_author_requires_bound_pending_revision() {
        let bound = seeded_definition(1, "Shift record", false);
        let mut fake = Fake::default();
        fake.pending = Some(authored_pending(
            bound.clone(),
            MenuImpactAssessment::initial(&bound),
            "author-1",
        ));
        let mut self_claim = context();
        self_claim.author_id = Some("editor-1".to_owned());
        let gate = publish_initial_http(
            &mut fake,
            &self_claim,
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert!(fake.published.is_some());
        let mut fake = Fake::default();
        fake.pending = Some(authored_pending(
            bound.clone(),
            MenuImpactAssessment::initial(&bound),
            "author-1",
        ));
        let mut distinct_claim = context();
        distinct_claim.author_id = Some("author-1".to_owned());
        let gate = publish_initial_http(
            &mut fake,
            &distinct_claim,
            &publish_input_for(draft(1, "Shift notes", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert!(fake.published.is_none());
        let mut fake = Fake::default();
        let gate = publish_initial_http(
            &mut fake,
            &distinct_claim,
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert!(fake.published.is_none());
        assert_eq!(fake.denied_gates.len(), 1);
    }

    async fn request_initial_review(fake: &mut Fake) -> MenuPublishGate {
        let input = MenuPublishHttpInput {
            draft: draft(1, "Shift record", true, "ext_shift_records"),
            decision: MenuHumanDecision::SentForReview,
            version_in_use: 0,
        };
        publish_initial_http(fake, &context(), &input).await.unwrap()
    }

    fn approver_context() -> MenuPublishContext {
        let mut approver = context();
        approver.actor_id = Some("approver-1".to_owned());
        approver.author_id = Some("approver-1".to_owned());
        approver
    }

    #[tokio::test]
    async fn publish_initial_sent_for_review_then_distinct_approver_publishes() {
        let mut fake = Fake::default();
        let gate = request_initial_review(&mut fake).await;
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(gate.decision, MenuHumanDecision::SentForReview);
        assert_eq!(gate.actor_id.as_deref(), Some("editor-1"));
        assert!(fake.published.is_none());
        assert!(fake.denied_gates.is_empty());
        let pending = fake.pending.clone().unwrap();
        assert_eq!(pending.1.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(pending.0.content_hash(), pending.1.assessment.content_hash);
        let gate = publish_initial_http(
            &mut fake,
            &context(),
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert!(fake.published.is_none());
        let gate = publish_initial_http(
            &mut fake,
            &approver_context(),
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
        assert!(fake.pending.is_none());
    }

    #[tokio::test]
    async fn publish_initial_sent_for_review_cannot_take_over_pending_review() {
        let mut fake = Fake::default();
        request_initial_review(&mut fake).await;
        let mut other = context();
        other.actor_id = Some("editor-2".to_owned());
        let changed = MenuPublishHttpInput {
            draft: draft(1, "Shift notes", true, "ext_shift_records"),
            decision: MenuHumanDecision::SentForReview,
            version_in_use: 0,
        };
        let error = publish_initial_http(&mut fake, &other, &changed)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_STORED_DRAFT_MISMATCH");
        let pending = fake.pending.as_ref().unwrap();
        assert_eq!(pending.0.title, "Shift record");
        assert_eq!(pending.1.actor_id.as_deref(), Some("editor-1"));
        assert!(fake.published.is_none());
        let same = MenuPublishHttpInput {
            draft: draft(1, "Shift record", true, "ext_shift_records"),
            decision: MenuHumanDecision::SentForReview,
            version_in_use: 0,
        };
        let error = publish_initial_http(&mut fake, &other, &same)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_PENDING_AUTHOR_MISMATCH");
        let pending = fake.pending.as_ref().unwrap();
        assert_eq!(pending.0.title, "Shift record");
        assert_eq!(pending.1.actor_id.as_deref(), Some("editor-1"));
        assert!(fake.published.is_none());
        assert!(fake.denied_gates.is_empty());
    }

    #[tokio::test]
    async fn publish_initial_rejects_changed_stale_and_tampered_pending() {
        let mut fake = Fake::default();
        request_initial_review(&mut fake).await;
        let gate = publish_initial_http(
            &mut fake,
            &approver_context(),
            &publish_input_for(draft(1, "Shift notes", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert!(fake.published.is_none());
        let mut fake = Fake::default();
        request_initial_review(&mut fake).await;
        fake.pending.as_mut().unwrap().1.assessment.content_hash = "stale".to_owned();
        let gate = publish_initial_http(
            &mut fake,
            &approver_context(),
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert!(fake.published.is_none());
        let mut fake = Fake::default();
        request_initial_review(&mut fake).await;
        fake.pending.as_mut().unwrap().0.title = "Tampered".to_owned();
        let gate = publish_initial_http(
            &mut fake,
            &approver_context(),
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert!(fake.published.is_none());
    }

    #[tokio::test]
    async fn review_decision_publishes_initial_pending_and_rejects_self_and_stale() {
        let mut fake = Fake::default();
        request_initial_review(&mut fake).await;
        let decision = MenuReviewDecisionHttpInput {
            decision: MenuHumanDecision::PublishApproved,
            version_in_use: 0,
        };
        let gate = review_decision_http(&mut fake, &context(), "menu-shift-record", &decision)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert!(fake.published.is_none());
        assert!(fake.pending.is_some());
        let gate = review_decision_http(
            &mut fake,
            &approver_context(),
            "menu-shift-record",
            &decision,
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
        assert!(fake.pending.is_none());
        let mut fake = Fake::default();
        request_initial_review(&mut fake).await;
        fake.pending.as_mut().unwrap().1.assessment.content_hash = "stale".to_owned();
        let gate = review_decision_http(
            &mut fake,
            &approver_context(),
            "menu-shift-record",
            &decision,
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
        assert!(fake.published.is_none());
    }

    #[tokio::test]
    async fn review_decision_approves_initial_pending_with_empty_recorded_hash() {
        let mut fake = Fake::default();
        request_initial_review(&mut fake).await;
        fake.pending.as_mut().unwrap().1.assessment.content_hash = String::new();
        let decision = MenuReviewDecisionHttpInput {
            decision: MenuHumanDecision::PublishApproved,
            version_in_use: 0,
        };
        let gate = review_decision_http(
            &mut fake,
            &approver_context(),
            "menu-shift-record",
            &decision,
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
        assert!(fake.pending.is_none());
    }

    #[tokio::test]
    async fn publish_http_approves_pending_with_empty_recorded_hash() {
        let mut fake = Fake::default();
        let allowed = publish_context(true);
        let initial_definition = seeded_definition(1, "Shift record", false);
        fake.pending = Some(authored_pending(
            initial_definition.clone(),
            MenuImpactAssessment::initial(&initial_definition),
            "author-1",
        ));
        let gate = publish_initial_http(
            &mut fake,
            &allowed,
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        let pending_input = MenuPublishHttpInput {
            draft: money_draft(2, "Shift record"),
            decision: MenuHumanDecision::Pending,
            version_in_use: 1,
        };
        let gate = publish_http(&mut fake, &allowed, &pending_input)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        fake.pending.as_mut().unwrap().1.assessment.content_hash = String::new();
        let mut approver = allowed.clone();
        approver.actor_id = Some("approver-1".to_owned());
        let approve_input = MenuPublishHttpInput {
            draft: money_draft(2, "Shift record"),
            decision: MenuHumanDecision::PublishApproved,
            version_in_use: 1,
        };
        let gate = publish_http(&mut fake, &approver, &approve_input)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(fake.published.as_ref().unwrap().version, 2);
        assert!(fake.pending.is_none());
    }

    #[tokio::test]
    async fn publish_initial_approves_pending_with_empty_recorded_hash() {
        let mut fake = Fake::default();
        request_initial_review(&mut fake).await;
        fake.pending.as_mut().unwrap().1.assessment.content_hash = String::new();
        let gate = publish_initial_http(
            &mut fake,
            &context(),
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert!(fake.published.is_none());
        let gate = publish_initial_http(
            &mut fake,
            &approver_context(),
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
        assert!(fake.pending.is_none());
        let mut fake = Fake::default();
        request_initial_review(&mut fake).await;
        fake.pending.as_mut().unwrap().1.assessment.content_hash = String::new();
        fake.pending.as_mut().unwrap().0.title = "Tampered".to_owned();
        let gate = publish_initial_http(
            &mut fake,
            &approver_context(),
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert!(fake.published.is_none());
    }

    #[tokio::test]
    async fn publish_initial_resubmits_pending_with_empty_recorded_hash() {
        let mut fake = Fake::default();
        request_initial_review(&mut fake).await;
        fake.pending.as_mut().unwrap().1.assessment.content_hash = String::new();
        let resubmit = MenuPublishHttpInput {
            draft: draft(1, "Shift record", true, "ext_shift_records"),
            decision: MenuHumanDecision::SentForReview,
            version_in_use: 0,
        };
        let err = publish_initial_http(&mut fake, &approver_context(), &resubmit)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_PUBLISH_PENDING_AUTHOR_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        let gate = publish_initial_http(&mut fake, &context(), &resubmit)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(gate.decision, MenuHumanDecision::SentForReview);
        assert_eq!(gate.actor_id.as_deref(), Some("editor-1"));
        assert!(fake.published.is_none());
        assert!(fake.denied_gates.is_empty());
        assert!(fake.pending.is_some());
    }

    #[tokio::test]
    async fn publish_initial_legacy_replay_revalidates_rights_and_rejects_stale_version() {
        let mut fake = Fake::default();
        request_initial_review(&mut fake).await;
        fake.pending.as_mut().unwrap().1.assessment.content_hash = String::new();
        let resubmit = MenuPublishHttpInput {
            draft: draft(1, "Shift record", true, "ext_shift_records"),
            decision: MenuHumanDecision::SentForReview,
            version_in_use: 1,
        };
        let err = publish_initial_http(&mut fake, &context(), &resubmit)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_PUBLISH_STORED_DRAFT_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        let err = publish_initial_http(
            &mut fake,
            &approver_context(),
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 1),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_PUBLISH_STORED_DRAFT_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        let stored_hash = {
            let pending = fake.pending.as_ref().unwrap();
            assert_eq!(pending.0.title, "Shift record");
            assert_eq!(pending.1.actor_id.as_deref(), Some("editor-1"));
            assert!(pending.1.assessment.content_hash.is_empty());
            pending.0.content_hash()
        };
        assert!(fake.published.is_none());
        assert!(fake.denied_gates.is_empty());
        let mut revoked = context();
        revoked.has_publish_permission = false;
        let resubmit = MenuPublishHttpInput {
            draft: draft(1, "Shift record", true, "ext_shift_records"),
            decision: MenuHumanDecision::SentForReview,
            version_in_use: 0,
        };
        let gate = publish_initial_http(&mut fake, &revoked, &resubmit)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        assert!(!gate.has_publish_permission);
        assert_eq!(gate.assessment.content_hash, stored_hash);
        assert!(fake.published.is_none());
        assert!(fake.pending.is_some());
    }

    #[tokio::test]
    async fn review_money_write_gates_money_affecting_pending_draft() {
        let mut fake = Fake::default();
        let denied = publish_context(false);
        let allowed = publish_context(true);
        let initial_definition = seeded_definition(1, "Shift record", false);
        fake.pending = Some(authored_pending(
            initial_definition.clone(),
            MenuImpactAssessment::initial(&initial_definition),
            "author-1",
        ));
        let gate = publish_initial_http(
            &mut fake,
            &denied,
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        let pending_input = MenuPublishHttpInput {
            draft: money_draft(2, "Shift record"),
            decision: MenuHumanDecision::Pending,
            version_in_use: 1,
        };
        let gate = publish_http(&mut fake, &allowed, &pending_input)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        assert!(fake.pending.is_some());
        let decision = MenuReviewDecisionHttpInput {
            decision: MenuHumanDecision::PublishApproved,
            version_in_use: 1,
        };
        let gate = review_decision_http(&mut fake, &denied, "menu-shift-record", &decision)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MoneyWriteDenied);
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
        assert!(fake.pending.is_some());
        assert!(fake.denied_gates.iter().any(|gate| {
            gate.reason == MenuPublishGateReason::MoneyWriteDenied
                && gate.actor_id.as_deref() == Some("editor-1")
        }));
        let gate = review_decision_http(&mut fake, &allowed, "menu-shift-record", &decision)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
        assert!(fake.pending.is_some());
        let mut approver = allowed.clone();
        approver.actor_id = Some("approver-1".to_owned());
        let gate = review_decision_http(&mut fake, &approver, "menu-shift-record", &decision)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(fake.published.as_ref().unwrap().version, 2);
        assert!(fake.pending.is_none());
    }

    #[tokio::test]
    async fn review_decision_without_permission_records_denied_audit() {
        let mut fake = Fake::default();
        let allowed = context();
        let initial_definition = seeded_definition(1, "Shift record", false);
        fake.pending = Some(authored_pending(
            initial_definition.clone(),
            MenuImpactAssessment::initial(&initial_definition),
            "author-1",
        ));
        let gate = publish_initial_http(
            &mut fake,
            &allowed,
            &publish_input_for(draft(1, "Shift record", true, "ext_shift_records"), 0),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        let pending_input = MenuPublishHttpInput {
            draft: draft(2, "Shift notes", true, "ext_shift_records"),
            decision: MenuHumanDecision::Pending,
            version_in_use: 1,
        };
        let gate = publish_http(&mut fake, &allowed, &pending_input)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        let mut denied = context();
        denied.has_publish_permission = false;
        let decision = MenuReviewDecisionHttpInput {
            decision: MenuHumanDecision::PublishApproved,
            version_in_use: 1,
        };
        let gate = review_decision_http(&mut fake, &denied, "menu-shift-record", &decision)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MissingPermission);
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
        assert!(fake.pending.is_some());
        assert_eq!(fake.denied_gates.len(), 1);
        assert_eq!(
            fake.denied_gates[0].reason,
            MenuPublishGateReason::MissingPermission
        );
        assert_eq!(fake.denied_gates[0].actor_id.as_deref(), Some("editor-1"));
    }

    #[tokio::test]
    async fn review_decision_denies_low_self_approval_before_publication() {
        let mut fake = Fake::default();
        let published = seeded_definition(2, "Shift notes", true);
        let stored = seeded_definition(3, "Shift notes v3", false);
        let assessment = classify_menu_impact(&published, &stored);
        let record = assessment
            .clone()
            .decide(MenuHumanDecision::Pending, Some("editor-1".to_owned()), 2);
        let gate = gate_menu_publish(&assessment, &record, true);
        fake.published = Some(published);
        fake.pending = Some((stored, gate));
        let decision = MenuReviewDecisionHttpInput {
            decision: MenuHumanDecision::PublishApproved,
            version_in_use: 2,
        };
        let gate = review_decision_http(&mut fake, &context(), "menu-shift-record", &decision)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
        assert_eq!(fake.published.as_ref().unwrap().version, 2);
        assert!(fake.pending.is_some());
        let mut approver = context();
        approver.actor_id = Some("approver-1".to_owned());
        let gate = review_decision_http(&mut fake, &approver, "menu-shift-record", &decision)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(fake.published.as_ref().unwrap().version, 3);
        assert!(fake.pending.is_none());
    }

    #[tokio::test]
    async fn review_decision_rejects_wrong_route_redeemer_of_approved_pending() {
        let mut fake = Fake::default();
        let published = seeded_definition(2, "Shift notes", true);
        let stored = seeded_definition(3, "Shift notes v3", false);
        let assessment = classify_menu_impact(&published, &stored);
        let record = assessment.clone().decide(
            MenuHumanDecision::PublishApproved,
            Some("approver-1".to_owned()),
            2,
        );
        let gate = gate_menu_publish_routed(
            &assessment,
            &record,
            true,
            &context().approver_roles,
            true,
            Some("editor-1"),
        );
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        fake.published = Some(published);
        fake.pending = Some((stored, gate));
        let decision = MenuReviewDecisionHttpInput {
            decision: MenuHumanDecision::PublishApproved,
            version_in_use: 2,
        };
        let mut other = context();
        other.actor_id = Some("approver-2".to_owned());
        let gate = review_decision_http(&mut fake, &other, "menu-shift-record", &decision)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            gate.reason,
            MenuPublishGateReason::ApprovalRouteNotSatisfied
        );
        assert_eq!(fake.published.as_ref().unwrap().version, 2);
        assert!(fake.pending.is_some());
        let mut approver = context();
        approver.actor_id = Some("approver-1".to_owned());
        let gate = review_decision_http(&mut fake, &approver, "menu-shift-record", &decision)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(fake.published.as_ref().unwrap().version, 3);
    }

    #[tokio::test]
    async fn review_decision_accepts_adjusted_narrowing_and_rejects_stale_pending() {
        let published = seeded_definition(1, "Shift record", true);
        let mut stored = seeded_definition(2, "Shift record", false);
        stored.fields[0].read_audience = vec!["managers".to_owned()];
        let assessment =
            adjust_narrowing(&published, &stored, &classify_menu_impact(&published, &stored));
        let record = assessment
            .clone()
            .decide(MenuHumanDecision::Pending, Some("editor-1".to_owned()), 1);
        let gate = gate_menu_publish(&assessment, &record, true);
        let mut fake = Fake::default();
        fake.published = Some(published.clone());
        fake.pending = Some((stored.clone(), gate.clone()));
        let mut approver = context();
        approver.actor_id = Some("approver-1".to_owned());
        let decision = MenuReviewDecisionHttpInput {
            decision: MenuHumanDecision::PublishApproved,
            version_in_use: 1,
        };
        let gate = review_decision_http(&mut fake, &approver, "menu-shift-record", &decision)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(fake.published.as_ref().unwrap().version, 2);
        let mut fake = Fake::default();
        fake.published = Some(published);
        fake.pending = Some((stored, gate));
        fake.pending.as_mut().unwrap().0.title = "Tampered".to_owned();
        let gate = review_decision_http(&mut fake, &approver, "menu-shift-record", &decision)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
        assert!(fake.pending.is_some());
    }

    #[tokio::test]
    async fn list_assessments_requires_publish_permission() {
        let mut fake = Fake::default();
        let allowed = context();
        let denied_input = MenuPublishHttpInput {
            draft: draft(1, "Shift record", true, "ext_shift_records"),
            decision: MenuHumanDecision::PublishDenied,
            version_in_use: 0,
        };
        let gate = publish_initial_http(&mut fake, &allowed, &denied_input)
            .await
            .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        let rows = list_assessments_http(&mut fake, &allowed, "menu-shift-record", 100)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].reason, MenuPublishGateReason::PublishDenied);
        assert_eq!(rows[0].actor_id.as_deref(), Some("editor-1"));
        let mut denied = context();
        denied.has_publish_permission = false;
        let err = list_assessments_http(&mut fake, &denied, "menu-shift-record", 100)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_AUDIT_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        let rows = list_assessments_http(&mut fake, &allowed, "menu-other", 100)
            .await
            .unwrap();
        assert!(rows.is_empty());
    }

    fn edit_store() -> Fake {
        let mut fake = seeded_store();
        fake.stored = vec![
            StoredMenuSubmission {
                id: 7,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: [("note".to_owned(), serde_json::json!("Morning shift"))]
                    .into_iter()
                    .collect(),
            },
            StoredMenuSubmission {
                id: 8,
                version: 1,
                actor_id: "other-1".to_owned(),
                branch_id: Some("branch-1".to_owned()),
                department_id: Some("department-1".to_owned()),
                values: [("note".to_owned(), serde_json::json!("Other shift"))]
                    .into_iter()
                    .collect(),
            },
        ];
        fake
    }

    #[tokio::test]
    async fn edit_submission_http_scopes_own_foreign_and_write_all_rows() {
        let mut fake = edit_store();
        let context = submission_context();
        let validated = edit_menu_submission_http(
            &mut fake,
            &context,
            "menu-shift-record",
            7,
            &submission_input(1, serde_json::json!({"note": "Evening shift"})),
        )
        .await
        .unwrap();
        assert_eq!(
            validated.values.get("note"),
            Some(
                &crate::supplementary_menu::domain_supplementary_menu::MenuSubmissionValue::Text(
                    "Evening shift".to_owned()
                )
            )
        );
        assert_eq!(fake.stored[0].values["note"], "Evening shift");
        let err = edit_menu_submission_http(
            &mut fake,
            &context,
            "menu-shift-record",
            8,
            &submission_input(1, serde_json::json!({"note": "Forged shift"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
        assert_eq!(fake.stored[1].values["note"], "Other shift");
        let mut all = submission_context();
        all.write_all_records = true;
        edit_menu_submission_http(
            &mut fake,
            &all,
            "menu-shift-record",
            8,
            &submission_input(1, serde_json::json!({"note": "Corrected shift"})),
        )
        .await
        .unwrap();
        assert_eq!(fake.stored[1].actor_id, "other-1");
        assert_eq!(fake.stored[1].values["note"], "Corrected shift");
        let mut anonymous = submission_context();
        anonymous.actor_id = None;
        anonymous.write_all_records = true;
        let err = edit_menu_submission_http(
            &mut fake,
            &anonymous,
            "menu-shift-record",
            7,
            &submission_input(1, serde_json::json!({"note": "Evening shift"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_UNAUTHENTICATED");
        assert_eq!(err.kind, FailureKind::Unauthenticated);
    }

    #[tokio::test]
    async fn edit_submission_http_money_write_gates_money_fields() {
        let mut fake = read_store();
        let context = submission_context();
        let err = edit_menu_submission_http(
            &mut fake,
            &context,
            "menu-shift-record",
            7,
            &submission_input(
                1,
                serde_json::json!({"note": "Evening shift", "amount": 1250}),
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        assert_eq!(fake.stored[0].values["note"], "Morning shift");
    }

    #[tokio::test]
    async fn nested_money_fields_require_money_permission_on_submit_and_edit() {
        let mut fake = read_store();
        let context = submission_context();
        for values in [
            serde_json::json!({"note": {"amount": 1250}}),
            serde_json::json!({"note": [{"amount": 1250}]}),
            serde_json::json!({"note": {"detail": {"amount": 1250}}}),
        ] {
            let input = submission_input(1, values);
            let err = submit_menu_http(
                &mut fake,
                &context,
                "menu-shift-record",
                &input,
                "nested-money-key",
            )
            .await
            .unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
            assert_eq!(err.kind, FailureKind::Forbidden);
            let err = edit_menu_submission_http(
                &mut fake,
                &context,
                "menu-shift-record",
                7,
                &input,
            )
            .await
            .unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
            assert_eq!(err.kind, FailureKind::Forbidden);
            let err = validated_submission_http(&mut fake, &context, "menu-shift-record", &input)
                .await
                .unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
            assert_eq!(err.kind, FailureKind::Forbidden);
        }
        assert!(fake.submissions.is_empty());
        assert_eq!(fake.stored[0].values["note"], "Morning shift");
    }

    #[tokio::test]
    async fn read_http_never_discloses_nested_money_values() {
        let mut fake = read_store();
        fake.stored[0].values.insert(
            "note".to_owned(),
            serde_json::json!({"amount": 1250}),
        );
        fake.stored[0].values.insert(
            "amount".to_owned(),
            serde_json::json!({"amount": 1250}),
        );
        let reader = read_context(&["auditors"], true, true);
        let rows = read_menu_submissions_http(&mut fake, &reader, "menu-shift-record", 1)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].values.contains_key("note"));
        assert!(!rows[0].values.contains_key("amount"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_submission_edit_updates_own_row_and_denies_foreign_row() {
        let store = Arc::new(tokio::sync::Mutex::new(edit_store()));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_review_backend(store.clone(), ctx.clone(), keys.clone()).await;
        let own_path =
            "/api/v1/holdings/acme/agent/supplementary-menus/menu-shift-record/submissions/7";
        let (status, body) = http(
            addr,
            post(
                own_path,
                "edit-key-1",
                &submission_body(1, serde_json::json!({"note": "Evening shift"})),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["values"]["note"], "Evening shift");
        assert_eq!(body["data"]["version"], 1);
        {
            let stored = store.lock().await;
            assert_eq!(stored.stored[0].values["note"], "Evening shift");
            assert_eq!(stored.stored[0].actor_id, "editor-1");
            assert!(stored.submissions.is_empty());
        }
        let foreign_path =
            "/api/v1/holdings/acme/agent/supplementary-menus/menu-shift-record/submissions/8";
        let (status, body) = http(
            addr,
            post(
                foreign_path,
                "edit-key-2",
                &submission_body(1, serde_json::json!({"note": "Forged shift"})),
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MENU_SUBMISSION_NOT_FOUND");
        {
            let stored = store.lock().await;
            assert_eq!(stored.stored[1].values["note"], "Other shift");
        }
        let bad_path =
            "/api/v1/holdings/acme/agent/supplementary-menus/menu-shift-record/submissions/zero";
        let (status, body) = http(
            addr,
            post(
                bad_path,
                "edit-key-3",
                &submission_body(1, serde_json::json!({"note": "Evening shift"})),
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "SUPPLEMENTARY_MENU_REQUEST_INVALID");
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http_initial_sent_for_review_then_approver_publishes() {
        let store = Arc::new(tokio::sync::Mutex::new(Fake::default()));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_review_backend(store.clone(), ctx.clone(), keys.clone()).await;
        let initial_path = "/api/v1/holdings/acme/agent/supplementary-menus/publish-initial";
        let review = publish_body(
            draft(1, "Shift record", true, "ext_shift_records"),
            "sent-for-review",
            0,
        );
        let (status, body) = http(addr, post(initial_path, "initial-review-key-1", &review)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "requires-review");
        assert_eq!(body["data"]["decision"], "sent-for-review");
        assert!(reread_published(&store).await.is_none());
        ctx.lock().await.actor_id = Some("approver-1".to_owned());
        let approved = publish_body(
            draft(1, "Shift record", true, "ext_shift_records"),
            "publish-approved",
            0,
        );
        let (status, body) =
            http(addr, post(initial_path, "initial-review-key-2", &approved)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "allowed");
        assert_eq!(reread_published(&store).await.unwrap().version, 1);
        server.abort();
    }
}
