//! Native Records employee-request LIST/DETAIL reads.
//!
//! The authorized composition transaction (Account session, selected Holding
//! workspace, `records.read` permission) is reused from `RecordsService`. All
//! request visibility comes from the existing owner facts already composed for
//! the RFQ boundary; no new ownership rule is invented here. A row outside the
//! caller's workspace/team/approval/prior-review relationships is a 404, the
//! same fail-closed answer the retained reader gives.
use super::{RecordsConfiguration, RecordsSources, context_value, scope};
use crate::procurement_rfq_access::{
    RfqRequestTeamHandler, rfq_request_detail_events, rfq_request_team_handlers,
};
use crate::procurement_rfq_approval::{RfqPriorReviewer, rfq_prior_reviewer};
use erpx_files_server::public::rfq_request_attachments::read_rfq_request_attachments;
use erpx_identity_access_server::public::{
    DeviceProof,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer,
        WorkAuthorizationRequest,
    },
};
use erpx_identity_access_server::public::rfq_request_membership::{
    rfq_request_service_member, rfq_request_service_owner,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use erpx_support_server::public::rfq_request_access::{
    rfq_in_service_workspace, rfq_request_team_name,
};
use erpx_people_payroll_server::public::staff_facts::staff_people;
use erpx_organization_server::public::staff_department_route::{
    DepartmentPersonFact, staff_department_route,
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

const TERMINAL: &[&str] = &["closed", "cancelled", "rejected"];
const EDITABLE: &[&str] = &["draft", "returned"];

/// Not found is the retained reader's answer for a request outside the current
/// workspace; it is deliberately indistinguishable from a missing row.
fn not_found() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::NotFound,
        "REQUEST_NOT_FOUND",
        "This request is not available to you.",
    )
}

fn invalid_row() -> Error {
    PersistenceError::new("RECORDS_REQUEST_READ_ROW_INVALID").into()
}

#[derive(Debug)]
pub struct RecordsReadHttpResponse {
    pub data: Value,
    pub context: Value,
}

pub struct RecordsReadService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: RecordsConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> RecordsReadService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: RecordsConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.read".into(),
            module: None,
            destination: "requests".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        move || {
            let mut request = input()?;
            request.mutation = false;
            Ok(request)
        }
    }

    /// One employee-request detail in the caller's authorized workspace.
    /// The default surface keeps evidence and omits the opt-in upload policy.
    pub async fn detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request_id: String,
    ) -> Result<RecordsReadHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.detail_with_options(host, proof, input, request_id, true, false)
            .await
    }

    /// Typed server-caller variant: evidence can be excluded and the upload
    /// authority projection can be requested explicitly. Both flags stay in
    /// Rust; TypeScript receives only the resulting typed projection.
    pub async fn detail_with_options<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request_id: String,
        include_evidence: bool,
        upload_policy: bool,
    ) -> Result<RecordsReadHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding_id().clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    let request_id = request_id.clone();
                    Box::pin(async move {
                        authorize(current, &holding)?;
                        let policy_now = clock.now().get();
                        let data = read_detail(
                            connection,
                            current,
                            &request_id,
                            policy_now,
                            include_evidence,
                            upload_policy,
                        )
                        .await?
                        .ok_or_else(not_found)?;
                        Ok(RecordsReadHttpResponse {
                            data,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }

    /// Employee requests visible in the caller's authorized workspace.
    pub async fn list<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<RecordsReadHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding_id().clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        authorize(current, &holding)?;
                        let policy_now = clock.now().get();
                        let data = read_list(connection, current, policy_now).await?;
                        Ok(RecordsReadHttpResponse {
                            data,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }
}

fn authorize(
    current: &AuthorizedWorkContext,
    holding: &erpx_platform_shared_server::public::HoldingId,
) -> Result<(), BusinessError> {
    if current.holding_id() != holding {
        return Err(scope());
    }
    current.require_permission("records.read")
}

#[derive(Clone)]
pub(crate) struct Access {
    pub(crate) own: bool,
    pub(crate) owner: bool,
    pub(crate) member: bool,
    pub(crate) approver: bool,
    pub(crate) assigned: bool,
    pub(crate) handlers: Vec<Value>,
    pub(crate) pool: Vec<String>,
    pub(crate) saved: Value,
}

/// Records `requestAccess`, composed from existing owner facts. Ownership,
/// active team membership, saved approval pool and prior decisions are the
/// only visibility sources; lacking all of them is a 404.
pub(crate) async fn request_access(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    row: &Value,
    policy_now: i64,
) -> Result<Option<Access>, Error> {
    let workspace = current.selection().workspace();
    let company = workspace.company_id.as_str();
    let approval = row.get("approval_json").and_then(Value::as_str).unwrap_or("");
    let saved: Value = serde_json::from_str(approval).unwrap_or(Value::Null);
    let text = |key: &str| row.get(key).and_then(Value::as_str);
    let branch = text("branch_id");
    let department = text("department_id");
    let in_scope = rfq_in_service_workspace(
        company,
        workspace.branch_id.as_ref().map(|id| id.as_str()),
        workspace.department_id.as_ref().map(|id| id.as_str()),
        company,
        branch,
        department,
    );
    let service_member = if in_scope {
        rfq_request_service_member(
            &mut *connection,
            company,
            current.user_id().as_str(),
            branch,
            department,
        )
        .await?
    } else {
        false
    };
    let owner = rfq_request_service_owner(
        &mut *connection,
        current.selection().assignment().id.as_str(),
        company,
        policy_now,
    )
    .await?;
    let handlers: Vec<RfqRequestTeamHandler> = rfq_request_team_handlers(
        &mut *connection,
        company,
        branch,
        department,
        text("team_id"),
    )
    .await?;
    let member = handlers
        .iter()
        .any(|handler| handler.user_id == current.user_id().as_str());
    let assigned = member
        && text("assignee_user_id")
            .is_some_and(|id| current.same_person_user_raw(id));
    let own = ["requester_user_id", "created_by"]
        .iter()
        .any(|key| text(key).is_some_and(|id| current.same_person_user_raw(id)));
    let pool: Vec<String> = saved
        .get("pool")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let step = saved
        .get("route")
        .and_then(|route| route.get("steps"))
        .and_then(Value::as_array)
        .and_then(|steps| {
            let index = saved
                .get("currentStep")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            steps.get(index)
        });
    let department_step = step
        .and_then(|step| step.get("snapshot"))
        .and_then(|snapshot| snapshot.get("departmentPolicyVersion"))
        .is_some();
    let step_index = saved
        .get("currentStep")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let designated = department_step
        && step
            .and_then(|step| step.get("userId"))
            .and_then(Value::as_str)
            .is_some_and(|id| current.same_person_user_raw(id))
        && department_step_current(
            &mut *connection,
            company,
            row,
            current,
            step_index,
        )
        .await?;
    // The retained reader treats a current pool member as an approver when the
    // saved step is a department policy step or the actor holds the workflow
    // role required by that step. Finance stages have no service-team row, so
    // membership must not gate them.
    let required_role = step
        .and_then(|step| step.get("requiredRole"))
        .and_then(Value::as_str)
        .unwrap_or("people_manager");
    let role_permission = format!("workflow.{required_role}");
    let approver = designated
        || (pool.iter().any(|id| current.same_person_user_raw(id))
            && (department_step || current.has_permission(&role_permission)));
    let prior = rfq_prior_reviewer(approval, |id| current.same_person_user_raw(id))
        == RfqPriorReviewer::Yes;
    // The retained reader first requires workspace membership (or a designated
    // step), then a relationship to this row. Keep both gates in that order.
    if !(in_scope && service_member) && !designated {
        return Ok(None);
    }
    if !(own || owner || member || approver || prior) {
        return Ok(None);
    }
    let handlers = handlers
        .into_iter()
        .map(|handler| {
            json!({
                "user_id": handler.user_id,
                "responsibility": handler.responsibility,
                "name": handler.name,
            })
        })
        .collect();
    Ok(Some(Access {
        own,
        owner,
        member,
        approver,
        assigned,
        handlers,
        pool,
        saved,
    }))
}

/// Re-resolve the current department route for this request and require the
/// saved step index to still name the actor. This is the native equivalent of
/// the retained `departmentStepEligible` revalidation for policy steps.
async fn department_step_current(
    connection: &mut PgConnection,
    company: &str,
    row: &Value,
    current: &AuthorizedWorkContext,
    step_index: usize,
) -> Result<bool, Error> {
    let requester = row
        .get("requester_user_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if requester.is_empty() {
        return Ok(false);
    }
    let people = staff_people(&mut *connection, company)
        .await
        .map_err(PgTransactionError::Business)?;
    if people.iter().filter(|person| person.user_id == requester).count() != 1 {
        return Ok(false);
    }
    let facts: Vec<DepartmentPersonFact> = people
        .into_iter()
        .map(|person| DepartmentPersonFact {
            user_id: person.user_id,
            person_id: person.person_id,
            department_id: person.department_id,
            position_id: person.position_id,
            level_number: person.level_number,
            manager_person_id: person.manager_person_id,
            engagement_id: person.engagement_id,
            engagement_version: person.engagement_version,
        })
        .collect();
    let route = staff_department_route(connection, company, requester, &facts)
        .await
        .map_err(PgTransactionError::Business)?;
    Ok(route.blocked_reason.is_none()
        && route
            .steps
            .get(step_index)
            .is_some_and(|step| step.user_id == current.user_id().as_str()))
}

/// Native equivalent of the retained `employeeRequestUpload` edit/work/reply
/// and purpose decision. Computed from the same already-composed detail facts,
/// so the caller receives a typed projection instead of running TS policy.
fn project_upload_policy(
    state: &str,
    category: &str,
    actions: &[&str],
    relationship: &Value,
) -> Result<Value, BusinessError> {
    let has = |name: &str| actions.contains(&name);
    let can_edit = has("edit");
    let can_work = relationship.get("assigned").and_then(Value::as_bool).unwrap_or(false)
        && ["queued", "in_progress", "waiting_requester"].contains(&state);
    let can_reply = relationship.get("own").and_then(Value::as_bool).unwrap_or(false)
        && state == "waiting_requester";
    if !can_edit && !can_work && !can_reply {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "REQUEST_EVIDENCE_LOCKED",
            "Files can be added while preparing the request or carrying out the assigned work.",
        ));
    }
    let allowed_purpose = if can_edit { "request_evidence" } else { "fulfillment" };
    let allowed_purposes: Vec<&str> = if can_edit && category == "it" {
        vec!["request_evidence", "it_request_evidence"]
    } else {
        vec![allowed_purpose]
    };
    Ok(json!({
        "canEdit": can_edit,
        "canWork": can_work,
        "canReply": can_reply,
        "allowedPurpose": allowed_purpose,
        "allowedPurposes": allowed_purposes,
    }))
}

async fn read_detail(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    request_id: &str,
    policy_now: i64,
    include_evidence: bool,
    upload_policy: bool,
) -> Result<Option<Value>, Error> {
    let company = current.selection().workspace().company_id.as_str();
    let image: Option<String> = sqlx::query_scalar(
        "SELECT to_jsonb(r)::text FROM employee_requests r WHERE r.id=$1 AND r.company_id=$2",
    )
    .bind(request_id)
    .bind(company)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(image) = image else {
        return Ok(None);
    };
    let row: Value = serde_json::from_str(&image).map_err(|_| invalid_row())?;
    let Some(access) = request_access(&mut *connection, current, &row, policy_now).await? else {
        return Ok(None);
    };
    let state = row.get("state").and_then(Value::as_str).unwrap_or("");
    let kind = row.get("kind").and_then(Value::as_str).unwrap_or("");
    let team = row.get("team_id").and_then(Value::as_str);
    let assignee = row.get("assignee_user_id").and_then(Value::as_str);
    let events = if include_evidence {
        read_events(&mut *connection, company, request_id).await?
    } else {
        Vec::new()
    };
    let team_name = match team {
        Some(team) => rfq_request_team_name(&mut *connection, company, team).await?,
        None => None,
    };
    let children = if include_evidence {
        read_children(&mut *connection, company, request_id, current, policy_now).await?
    } else {
        Vec::new()
    };
    let attachments = if include_evidence {
        read_rfq_request_attachments(&mut *connection, request_id).await?
    } else {
        Vec::new()
    };
    let attachments = attachments
        .into_iter()
        .map(|item| {
            json!({
                "id": item.id,
                "original_name": item.original_name,
                "media_type": item.media_type,
                "bytes": item.bytes,
                "checksum_sha256": item.checksum_sha256,
                "purpose": item.purpose,
                "revision": item.revision,
            })
        })
        .collect::<Vec<_>>();
    let items = row
        .get("items_json")
        .and_then(Value::as_str)
        .and_then(|value| serde_json::from_str::<Value>(value).ok())
        .filter(|value| value.is_array())
        .unwrap_or_else(|| Value::Array(Vec::new()));
    let handler_name = |user: &str| {
        access
            .handlers
            .iter()
            .find(|handler| handler.get("user_id").and_then(Value::as_str) == Some(user))
            .and_then(|handler| handler.get("name").and_then(Value::as_str))
            .map(str::to_owned)
    };
    let assignee_name = assignee.map(|user| {
        handler_name(user).unwrap_or_else(|| "Assigned handler unavailable".to_owned())
    });
    let mut actions = Vec::new();
    if access.own && EDITABLE.contains(&state) {
        actions.extend(["edit", "submit", "cancel"]);
    }
    if access.own && state == "blocked" {
        actions.push("cancel");
    }
    if access.approver {
        actions.extend(["approve", "return", "reject"]);
    }
    let lead = access
        .handlers
        .iter()
        .any(|handler| handler.get("responsibility").and_then(Value::as_str) == Some("lead"));
    let actor_lead = access.handlers.iter().any(|handler| {
        handler.get("user_id").and_then(Value::as_str) == Some(current.user_id().as_str())
            && handler.get("responsibility").and_then(Value::as_str) == Some("lead")
    });
    if access.member
        && actor_lead
        && ["queued", "in_progress", "waiting_requester"].contains(&state)
    {
        actions.push("assign");
    }
    if !TERMINAL.contains(&state) && !EDITABLE.contains(&state) {
        actions.push("comment");
    }
    if access.assigned && state == "queued" {
        actions.push("start");
    }
    if access.assigned && state == "in_progress" {
        actions.extend(["ask", "resolve"]);
        if kind == "purchase" {
            actions.push("link-order");
        }
    }
    if access.own && state == "waiting_requester" {
        actions.push("reply");
    }
    if row.get("requester_user_id").and_then(Value::as_str)
        == Some(current.user_id().as_str())
        && ["resolved", "fulfilled"].contains(&state)
    {
        actions.extend(["confirm", "reopen"]);
    }
    if access.owner && !TERMINAL.contains(&state) && !EDITABLE.contains(&state) {
        actions.push("repair");
    }
    if access.member && kind == "service" && !TERMINAL.contains(&state) {
        actions.push("resource-request");
    }
    let saved_route = access.saved.get("route");
    let approval_stage = saved_route
        .and_then(|route| route.get("steps"))
        .and_then(Value::as_array)
        .and_then(|steps| {
            let index = access
                .saved
                .get("currentStep")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            steps.get(index)
        })
        .and_then(|step| step.get("stage"))
        .and_then(Value::as_str);
    let blocked = if state == "awaiting_approval" && access.pool.is_empty() {
        saved_route
            .and_then(|route| route.get("blockedReason"))
            .and_then(Value::as_str)
            .map(|value| Value::String(value.to_owned()))
            .unwrap_or_else(|| {
                Value::String("The independent approver is unavailable. Resolve the approval issue.".to_owned())
            })
    } else if team.is_some()
        && !TERMINAL.contains(&state)
        && !EDITABLE.contains(&state)
        && state != "awaiting_approval"
        && (!lead || (assignee.is_some() && handler_name(assignee.unwrap()).is_none()))
    {
        Value::String(
            "The assigned team or handler is unavailable. Reassign this request in Administration."
                .to_owned(),
        )
    } else {
        row.get("blocked_reason")
            .cloned()
            .unwrap_or(Value::Null)
    };
    let blocked_value = blocked.clone();
    let has_blocker = blocked
        .as_str()
        .is_some_and(|value| !value.is_empty());
    let responsible = if state == "awaiting_approval" {
        match approval_stage {
            Some("accounts_review") => "Accounting preparation",
            Some("accounts_approval") => "Accounting approval (Level 1–4)",
            _ => "Supervisor approval",
        }
    } else if state == "waiting_requester"
        || ["resolved", "fulfilled"].contains(&state)
        || EDITABLE.contains(&state)
    {
        "Requester"
    } else {
        team_name.as_deref().unwrap_or("Service setup")
    };
    let next = if has_blocker {
        "Resolve routing issue"
    } else if state == "awaiting_approval" {
        match approval_stage {
            Some("accounts_review") => "Prepare planned spending details",
            Some("accounts_approval") => "Approve planned spending before ordering",
            _ => "Review purpose and requested resources",
        }
    } else if state == "queued" {
        if assignee.is_some() { "Start work" } else { "Assign a handler" }
    } else if state == "in_progress" {
        match kind {
            "purchase" => "Prepare the purchase order and record fulfillment",
            "equipment" => "Record the equipment handover",
            _ => "Resolve the issue",
        }
    } else if state == "waiting_requester" {
        "Reply to the team"
    } else if ["resolved", "fulfilled"].contains(&state) {
        "Confirm completion or reopen"
    } else if EDITABLE.contains(&state) {
        "Complete and submit your request"
    } else if TERMINAL.contains(&state) {
        "No further action"
    } else {
        "Resolve routing issue"
    };
    let relationship = json!({
        "own": access.own,
        "assigned": access.assigned,
        "approval": access.approver,
        "team": access.member,
    });
    let visible_handlers = if access.member || access.owner {
        access.handlers.clone()
    } else {
        Vec::new()
    };
    let visible_pool = if access.owner {
        access.pool.clone()
    } else {
        Vec::new()
    };
    let mut detail = json!({
        "request": row,
        "items": items,
        "actions": actions,
        "blockedReason": blocked_value,
        "responsibleQueue": responsible,
        "assigneeName": assignee_name,
        "nextAction": next,
        "handlers": visible_handlers,
        "approvers": visible_pool,
        "events": events,
        "attachments": attachments,
        "children": children,
        "relationship": relationship,
    });
    if upload_policy {
        let category = row.get("category").and_then(Value::as_str).unwrap_or("");
        detail["uploadPolicy"] = project_upload_policy(state, category, &actions, &relationship)?;
    }
    Ok(Some(detail))
}

async fn read_events(
    connection: &mut PgConnection,
    company: &str,
    request: &str,
) -> Result<Vec<Value>, Error> {
    let events = rfq_request_detail_events(connection, company, request).await?;
    Ok(events
        .into_iter()
        .map(|event| {
            json!({
                "id": event.id,
                "action": event.action,
                "actor_id": event.actor_id,
                "actor_name": event.actor_name,
                "note": event.note,
                "evidence_json": event.evidence_json,
                "request_version": event.request_version,
                "created_at": event.created_at,
            })
        })
        .collect())
}

async fn read_children(
    connection: &mut PgConnection,
    company: &str,
    request: &str,
    current: &AuthorizedWorkContext,
    policy_now: i64,
) -> Result<Vec<Value>, Error> {
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT id,title,kind,state FROM employee_requests \
         WHERE parent_request_id=$1 AND company_id=$2 ORDER BY created_at LIMIT 50",
    )
    .bind(request)
    .bind(company)
    .fetch_all(&mut *connection)
    .await?;
    let mut visible = Vec::new();
    for (id, title, kind, state) in rows {
        let image: Option<String> = sqlx::query_scalar(
            "SELECT to_jsonb(r)::text FROM employee_requests r WHERE r.id=$1 AND r.company_id=$2",
        )
        .bind(&id)
        .bind(company)
        .fetch_optional(&mut *connection)
        .await?;
        let Some(image) = image else {
            continue;
        };
        let row: Value = serde_json::from_str(&image).map_err(|_| invalid_row())?;
        if request_access(&mut *connection, current, &row, policy_now)
            .await?
            .is_some()
        {
            visible.push(json!({"id": id, "title": title, "kind": kind, "state": state}));
        }
    }
    Ok(visible)
}

async fn read_list(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    policy_now: i64,
) -> Result<Value, Error> {
    let workspace = current.selection().workspace();
    let company = workspace.company_id.as_str();
    let owner = rfq_request_service_owner(
        &mut *connection,
        current.selection().assignment().id.as_str(),
        company,
        policy_now,
    )
    .await?;
    let ids = erpx_identity_access_server::public::control_read_plan::list_employee_request_candidate_ids(
        &mut *connection,
        company,
        workspace.branch_id.as_ref().map(|id| id.as_str()),
        workspace.department_id.as_ref().map(|id| id.as_str()),
        owner,
        current.user_id().as_str(),
    )
    .await?;
    let mut visible = Vec::new();
    for id in ids {
        let image: Option<String> = sqlx::query_scalar(
            "SELECT to_jsonb(r)::text FROM employee_requests r WHERE r.id=$1 AND r.company_id=$2",
        )
        .bind(&id)
        .bind(company)
        .fetch_optional(&mut *connection)
        .await?;
        let Some(image) = image else {
            continue;
        };
        let row: Value = serde_json::from_str(&image).map_err(|_| invalid_row())?;
        if request_access(&mut *connection, current, &row, policy_now)
            .await?
            .is_some()
        {
            visible.push(row);
        }
    }
    Ok(Value::Array(visible))
}
