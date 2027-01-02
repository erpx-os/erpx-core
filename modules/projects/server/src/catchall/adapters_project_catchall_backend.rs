//! Owner-local delegating backend for the Projects `[[...path]]` catch-all
//! router (`project_catchall_http`, wave 1).
//!
//! The wave-1 router owns only transport: target/origin/key/body checks and
//! the TS branch dispatch. This adapter is the composition-pluggable
//! [`ProjectsCatchallBackend`] that completes the retained TS semantics
//! (`staff-api.ts`, resource `"projects"`) by delegating each kind to the
//! already-sliced typed sibling transports in this crate:
//!
//! - List / Detail project / Milestones reads → `ProjectReadHttpBackend`.
//! - Detail members → `ProjectMemberHttpBackend` (the roster in TS order:
//!   project, then members, then Operations tasks, each awaited in turn).
//! - Work-logs read and work-log save/review → `ProjectActualsHttpBackend`
//!   (`list_actual_rows(costs = false)`; review is the typed decide call,
//!   matching the loopback client's `/decision` endpoint).
//! - `project.save` → `ProjectSaveHttpBackend`;
//!   `milestone.save` / `milestone.transition` →
//!   `ProjectMilestoneCommandHttpBackend`.
//! - Detail tasks → [`ProjectTasksPort`], supplied by composition from the
//!   Operations staff-tasks read (TS `listTasks(actor, id)`; returned here
//!   as the assembled JSON array). No cross-owner code lives in this crate.
//!
//! Command bodies parse through the sibling handlers' own body types
//! (`SaveProjectBody`, `SaveMilestoneBody`, `TransitionMilestoneBody`) and
//! the domain work-log commands, so trim/default/timestamp rules and the
//! typed slices' validation errors are inherited unchanged, exactly as the
//! typed endpoints answer the retained loopback client today. The returned
//! receipt is the sibling response `data`, unwrapped from its
//! `{data, context}` envelope; receipt-shape verification stays with the
//! typed backend, as on the loopback path. Work-context/session resolution
//! and purchase admission remain composition responsibilities inside the
//! sibling backends, which receive the forwarded headers untouched
//! (including the workspace branch/department headers the TS command port
//! scope adds).
//!
//! Wiring (lead, composition): build one target per registered Holding
//! whose backend is this adapter over the existing sibling backend
//! instances (`ProjectsBackend` for read/save/milestone/actuals, the
//! members target backend, and an Operations-backed `ProjectTasksPort`),
//! then mount `projects_catchall_router` ahead of the TS route.

use crate::actuals::adapters_project_actuals_http::{
    ProjectActualsHttpBackend, ProjectActualsHttpResponse, ProjectWorkLogDecisionHttpRequest,
    ProjectWorkLogHttpRequest,
};
use crate::catchall::adapters_project_catchall_http::{
    ProjectsCatchallBackend, ProjectsCatchallCommandKind, ProjectsCatchallCommandRequest,
    ProjectsCatchallFuture, ProjectsCatchallReadKind, ProjectsCatchallReadRequest,
};
use crate::commands::adapters_project_commands_http::{
    ProjectMilestoneCommandHttpBackend, ProjectMilestoneSaveHttpRequest,
    ProjectMilestoneTransitionHttpRequest, SaveMilestoneBody, TransitionMilestoneBody,
};
use crate::members::adapters_project_members_http::{ProjectMemberHttpBackend, ProjectMemberHttpRequest};
use crate::read::adapters_project_read_http::{ProjectReadHttpBackend, ProjectReadHttpRequest};
use crate::save::adapters_project_save_http::{ProjectSaveHttpBackend, ProjectSaveHttpRequest, SaveProjectBody};
use crate::actuals::domain_project_actuals::{DecideWorkLogCommand, SaveWorkLogCommand};
use crate::members::domain_project_members::ProjectMemberScope;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::{Value, json};
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

/// Operations staff-tasks read for the detail assembly, supplied by
/// composition. Returns the assembled TS `listTasks` JSON array value.
pub trait ProjectTasksPort: Send + Sync {
    fn list_tasks<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        project_id: &'a str,
    ) -> ProjectsCatchallFuture<'a, Value>;
}

/// [`ProjectsCatchallBackend`] delegating every kind to the typed sibling
/// backends of this crate plus the composition tasks port.
pub struct DelegatingProjectsCatchallBackend {
    pub read: Arc<dyn ProjectReadHttpBackend>,
    pub members: Arc<dyn ProjectMemberHttpBackend>,
    pub save: Arc<dyn ProjectSaveHttpBackend>,
    pub milestones: Arc<dyn ProjectMilestoneCommandHttpBackend>,
    pub actuals: Arc<dyn ProjectActualsHttpBackend>,
    pub tasks: Arc<dyn ProjectTasksPort>,
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Projects catch-all request.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECTS_CATCHALL_UNAVAILABLE",
        "The Projects catch-all service is unavailable.",
    )
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

/// Same bounded context rule as the sibling read/members transports: one
fn required_context(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique_header(headers, name)?
        .filter(|value| RecordId::new(*value).is_ok())
        .ok_or_else(request_invalid)?;
    Ok(value.to_owned())
}

fn context(headers: &HeaderMap) -> Result<(String, String), BusinessError> {
    Ok((required_context(headers, CONTEXT_COMPANY)?, String::new()))
}

fn value<T: serde::Serialize>(input: &T) -> Result<Value, BusinessError> {
    serde_json::to_value(input).map_err(|_| unavailable())
}

fn parse<T: serde::de::DeserializeOwned>(input: &Value) -> Result<T, BusinessError> {
    serde_json::from_value(input.clone()).map_err(|_| request_invalid())
}

fn required(value: Option<&str>) -> Result<&str, BusinessError> {
    value
        .filter(|item| !item.is_empty())
        .ok_or_else(request_invalid)
}

impl ProjectsCatchallBackend for DelegatingProjectsCatchallBackend {
    fn read<'a>(
        &'a self,
        request: ProjectsCatchallReadRequest<'a>,
    ) -> ProjectsCatchallFuture<'a, Value> {
        Box::pin(async move {
            let (company, user) = context(request.headers)?;
            let read_request = |project_id: Option<&'a str>| ProjectReadHttpRequest {
                host: request.host,
                holding_slug: request.holding_slug,
                company: &company,
                user: &user,
                project_id,
                headers: request.headers,
            };
            match request.kind {
                ProjectsCatchallReadKind::List => {
                    let rows = self.read.list_projects(read_request(None)).await?;
                    value(&rows)
                }
                ProjectsCatchallReadKind::Detail(id) => {
                    let project = self.read.read_project(read_request(Some(id))).await?;
                    let scope =
                        ProjectMemberScope::new(&company, id).map_err(|_| request_invalid())?;
                    let members = self
                        .members
                        .read(ProjectMemberHttpRequest {
                            host: request.host,
                            holding_slug: request.holding_slug,
                            company: &company,
                            user: &user,
                            project_id: scope.project_id.as_str(),
                            scope: &scope,
                            headers: request.headers,
                        })
                        .await?;
                    let tasks = self
                        .tasks
                        .list_tasks(request.host, request.holding_slug, request.headers, id)
                        .await?;
                    let confirmed = self.read.read_project(read_request(Some(id))).await?;
                    if confirmed.id != project.id
                        || confirmed.company_id != project.company_id
                        || confirmed.version != project.version
                    {
                        return Err(unavailable());
                    }
                    Ok(json!({
                        "project": value(&project)?,
                        "members": value(&members.members)?,
                        "tasks": tasks,
                    }))
                }
                ProjectsCatchallReadKind::Milestones(id) => {
                    let reply = self.read.list_milestones(read_request(Some(id))).await?;
                    value(&reply.milestones)
                }
                ProjectsCatchallReadKind::WorkLogs(id) => {
                    let reply = self
                        .actuals
                        .list_actual_rows(request.host, id, request.headers, false)
                        .await?;
                    Ok(reply.data)
                }
            }
        })
    }

    fn command<'a>(
        &'a self,
        request: ProjectsCatchallCommandRequest<'a>,
    ) -> ProjectsCatchallFuture<'a, Value> {
        Box::pin(async move {
            match request.kind {
                ProjectsCatchallCommandKind::ProjectSave => {
                    let body: SaveProjectBody = parse(request.input)?;
                    let input = body.command();
                    let reply = self
                        .save
                        .save(ProjectSaveHttpRequest {
                            host: request.host,
                            holding_slug: request.holding_slug,
                            project_id: request.project_id,
                            key: request.key,
                            headers: request.headers,
                            input: &input,
                        })
                        .await?;
                    Ok(reply.data)
                }
                ProjectsCatchallCommandKind::MilestoneSave => {
                    let project_id = required(request.project_id)?;
                    let body: SaveMilestoneBody = parse(request.input)?;
                    let input = body.command()?;
                    let reply = self
                        .milestones
                        .save(ProjectMilestoneSaveHttpRequest {
                            host: request.host,
                            holding_slug: request.holding_slug,
                            project_id,
                            milestone_id: request.record_id,
                            key: request.key,
                            headers: request.headers,
                            input: &input,
                        })
                        .await?;
                    Ok(reply.data)
                }
                ProjectsCatchallCommandKind::MilestoneTransition => {
                    let project_id = required(request.project_id)?;
                    let milestone_id = required(request.record_id)?;
                    let body: TransitionMilestoneBody = parse(request.input)?;
                    let input = body.command()?;
                    let reply = self
                        .milestones
                        .transition(ProjectMilestoneTransitionHttpRequest {
                            host: request.host,
                            holding_slug: request.holding_slug,
                            project_id,
                            milestone_id,
                            key: request.key,
                            headers: request.headers,
                            input: &input,
                        })
                        .await?;
                    Ok(reply.data)
                }
                ProjectsCatchallCommandKind::WorkLogSave => {
                    let project_id = required(request.project_id)?;
                    let input: SaveWorkLogCommand = parse(request.input)?;
                    let input = input.normalize();
                    let reply: ProjectActualsHttpResponse = self
                        .actuals
                        .save_work_log(ProjectWorkLogHttpRequest {
                            host: request.host,
                            holding_slug: request.holding_slug,
                            project_id,
                            key: request.key,
                            headers: request.headers,
                            input: &input,
                        })
                        .await?;
                    Ok(reply.data)
                }
                ProjectsCatchallCommandKind::WorkLogReview => {
                    let project_id = required(request.project_id)?;
                    let log_id = required(request.record_id)?;
                    let input: DecideWorkLogCommand = parse(request.input)?;
                    let input = input.normalize();
                    let reply: ProjectActualsHttpResponse = self
                        .actuals
                        .decide_work_log(ProjectWorkLogDecisionHttpRequest {
                            host: request.host,
                            holding_slug: request.holding_slug,
                            project_id,
                            log_id,
                            key: request.key,
                            headers: request.headers,
                            input: &input,
                        })
                        .await?;
                    Ok(reply.data)
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actuals::adapters_project_actuals_http::{
        ProjectActualsHttpFuture, ProjectCostAllocationDecisionHttpRequest,
        ProjectCostAllocationHttpRequest,
    };
    use crate::commands::adapters_project_commands_http::{
        ProjectCommandHttpFuture, ProjectCommandHttpResponse,
    };
    use crate::members::adapters_project_members_http::ProjectMemberHttpFuture;
    use crate::read::adapters_project_read_http::ProjectReadHttpFuture;
    use crate::save::adapters_project_save_http::{ProjectSaveHttpFuture, ProjectSaveHttpResponse};
    use crate::read::application_project_read::ProjectMilestones;
    use crate::members::domain_project_members::{ProjectMemberRow, ProjectMembers};
    use crate::read::domain_project_read::ProjectRow;
    use crate::wbs::domain_project_wbs::MilestoneRow;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    type Log = Arc<Mutex<Vec<String>>>;

    fn project_row() -> ProjectRow {
        ProjectRow {
            id: "project-1".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            title: "Alpha".into(),
            description: String::new(),
            owner_user_id: "user-1".into(),
            lifecycle_status: "active".into(),
            version: 2,
            updated_at: 7,
            is_owner: true,
            can_write: true,
        }
    }

    fn milestone_row() -> MilestoneRow {
        MilestoneRow {
            id: "milestone-1".into(),
            company_id: "company-1".into(),
            project_id: "project-1".into(),
            parent_milestone_id: None,
            ordinal_position: 0,
            title: "Kickoff".into(),
            description: String::new(),
            due_at: 1798833845,
            owner_user_id: "user-1".into(),
            owner_name: None,
            state: "planned".into(),
            is_overdue: false,
            version: 1,
            created_by: "user-1".into(),
            completed_at: None,
            created_at: 1,
            updated_at: 1,
            depends_on_ids: Vec::new(),
            depends_on_titles: Vec::new(),
            blocked_by_titles: Vec::new(),
            blocked_by_count: 0,
        }
    }

    struct FakeRead {
        log: Log,
        fail_project: bool,
        fail_second_project: bool,
        second_version: Option<i64>,
        project_calls: AtomicUsize,
    }

    impl ProjectReadHttpBackend for FakeRead {
        fn list_projects<'a>(
            &'a self,
            _request: ProjectReadHttpRequest<'a>,
        ) -> ProjectReadHttpFuture<'a, Vec<ProjectRow>> {
            self.log.lock().unwrap().push("list".into());
            Box::pin(async move { Ok(vec![project_row()]) })
        }

        fn read_project<'a>(
            &'a self,
            request: ProjectReadHttpRequest<'a>,
        ) -> ProjectReadHttpFuture<'a, ProjectRow> {
            self.log
                .lock()
                .unwrap()
                .push(format!("read_project:{}", request.user));
            let call = self.project_calls.fetch_add(1, Ordering::SeqCst);
            let fail = self.fail_project || (call > 0 && self.fail_second_project);
            let second_version = self.second_version;
            Box::pin(async move {
                if fail {
                    return Err(BusinessError::new(
                        FailureKind::NotFound,
                        "PROJECT_NOT_FOUND",
                        "Project not found.",
                    ));
                }
                let mut row = project_row();
                if call > 0 {
                    if let Some(version) = second_version {
                        row.version = version;
                    }
                }
                Ok(row)
            })
        }

        fn list_milestones<'a>(
            &'a self,
            _request: ProjectReadHttpRequest<'a>,
        ) -> ProjectReadHttpFuture<'a, ProjectMilestones> {
            self.log.lock().unwrap().push("list_milestones".into());
            Box::pin(async move {
                Ok(ProjectMilestones {
                    milestones: vec![milestone_row()],
                    is_owner: true,
                    can_write: true,
                })
            })
        }
    }

    struct FakeMembers {
        log: Log,
    }

    impl ProjectMemberHttpBackend for FakeMembers {
        fn read<'a>(
            &'a self,
            request: ProjectMemberHttpRequest<'a>,
        ) -> ProjectMemberHttpFuture<'a, ProjectMembers> {
            self.log
                .lock()
                .unwrap()
                .push(format!("members:{}", request.user));
            Box::pin(async move {
                Ok(ProjectMembers {
                    members: vec![
                        ProjectMemberRow {
                            user_id: "user-1".into(),
                        },
                        ProjectMemberRow {
                            user_id: "user-2".into(),
                        },
                    ],
                    is_owner: true,
                    can_write: true,
                })
            })
        }
    }

    struct FakeTasks {
        log: Log,
    }

    impl ProjectTasksPort for FakeTasks {
        fn list_tasks<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
            _project_id: &'a str,
        ) -> ProjectsCatchallFuture<'a, Value> {
            self.log.lock().unwrap().push("tasks".into());
            Box::pin(async move { Ok(json!([{"id": "task-1"}])) })
        }
    }

    struct FakeSave {
        log: Log,
    }

    impl ProjectSaveHttpBackend for FakeSave {
        fn save<'a>(
            &'a self,
            request: ProjectSaveHttpRequest<'a>,
        ) -> ProjectSaveHttpFuture<'a, ProjectSaveHttpResponse> {
            self.log.lock().unwrap().push(format!(
                "save:{}:{}:{}:{}:{}",
                request.project_id.unwrap_or("-"),
                request.key,
                request.input.title,
                request.input.expected_version,
                request.input.member_user_ids.len()
            ));
            Box::pin(async move {
                Ok(ProjectSaveHttpResponse {
                    data: json!({"id": "project-1", "version": 3}),
                    context: json!({}),
                })
            })
        }
    }

    struct FakeMilestones {
        log: Log,
    }

    impl ProjectMilestoneCommandHttpBackend for FakeMilestones {
        fn save<'a>(
            &'a self,
            request: ProjectMilestoneSaveHttpRequest<'a>,
        ) -> ProjectCommandHttpFuture<'a, ProjectCommandHttpResponse> {
            self.log.lock().unwrap().push(format!(
                "msave:{}:{}:{}:{}:{}:{}",
                request.project_id,
                request.milestone_id.unwrap_or("-"),
                request.input.due_at,
                request.input.expected_version,
                request.input.parent_supplied,
                request.input.reason
            ));
            Box::pin(async move {
                Ok(ProjectCommandHttpResponse {
                    data: json!({"id": "milestone-1", "version": 1}),
                    context: json!({}),
                })
            })
        }

        fn transition<'a>(
            &'a self,
            request: ProjectMilestoneTransitionHttpRequest<'a>,
        ) -> ProjectCommandHttpFuture<'a, ProjectCommandHttpResponse> {
            self.log.lock().unwrap().push(format!(
                "mtrans:{}:{}:{}:{}",
                request.project_id,
                request.milestone_id,
                request.input.action.as_str(),
                request.input.expected_version
            ));
            Box::pin(async move {
                Ok(ProjectCommandHttpResponse {
                    data: json!({"id": "milestone-1", "version": 2, "state": "in_progress"}),
                    context: json!({}),
                })
            })
        }
    }

    fn reply(data: Value) -> ProjectActualsHttpResponse {
        ProjectActualsHttpResponse {
            data,
            context: json!({}),
        }
    }

    struct FakeActuals {
        log: Log,
    }

    impl ProjectActualsHttpBackend for FakeActuals {
        fn list_actual_rows<'a>(
            &'a self,
            _host: &'a str,
            project_id: &'a str,
            _headers: &'a HeaderMap,
            costs: bool,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            self.log
                .lock()
                .unwrap()
                .push(format!("actual_rows:{project_id}:{costs}"));
            Box::pin(async move { Ok(reply(json!([{"id": "log-1"}]))) })
        }

        fn list_cost_sources<'a>(
            &'a self,
            _host: &'a str,
            _project_id: &'a str,
            _headers: &'a HeaderMap,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            Box::pin(async move { Err(unavailable()) })
        }

        fn list_finance_cost_sources<'a>(
            &'a self,
            _host: &'a str,
            _origin: &'a str,
            _query: Option<&'a str>,
            _headers: &'a HeaderMap,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            Box::pin(async move { Err(unavailable()) })
        }

        fn save_work_log<'a>(
            &'a self,
            request: ProjectWorkLogHttpRequest<'a>,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            self.log.lock().unwrap().push(format!(
                "wlog-save:{}:{}:{}",
                request.project_id, request.input.work_date, request.input.minutes
            ));
            Box::pin(async move { Ok(reply(json!({"id": "log-1", "version": 1}))) })
        }

        fn decide_work_log<'a>(
            &'a self,
            request: ProjectWorkLogDecisionHttpRequest<'a>,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            self.log.lock().unwrap().push(format!(
                "wlog-decide:{}:{}:{}:{}",
                request.project_id,
                request.log_id,
                request.input.action.as_str(),
                request.input.reason
            ));
            Box::pin(async move {
                Ok(reply(
                    json!({"id": "log-1", "version": 2, "state": "approved"}),
                ))
            })
        }

        fn create_cost<'a>(
            &'a self,
            _request: ProjectCostAllocationHttpRequest<'a>,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            Box::pin(async move { Err(unavailable()) })
        }

        fn decide_cost<'a>(
            &'a self,
            _request: ProjectCostAllocationDecisionHttpRequest<'a>,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            Box::pin(async move { Err(unavailable()) })
        }
    }

    fn backend(log: &Log, fail_project: bool) -> DelegatingProjectsCatchallBackend {
        backend_with(log, fail_project, false, None)
    }

    fn backend_with(
        log: &Log,
        fail_project: bool,
        fail_second_project: bool,
        second_version: Option<i64>,
    ) -> DelegatingProjectsCatchallBackend {
        DelegatingProjectsCatchallBackend {
            read: Arc::new(FakeRead {
                log: log.clone(),
                fail_project,
                fail_second_project,
                second_version,
                project_calls: AtomicUsize::new(0),
            }),
            members: Arc::new(FakeMembers { log: log.clone() }),
            save: Arc::new(FakeSave { log: log.clone() }),
            milestones: Arc::new(FakeMilestones { log: log.clone() }),
            actuals: Arc::new(FakeActuals { log: log.clone() }),
            tasks: Arc::new(FakeTasks { log: log.clone() }),
        }
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-erpx-context-company",
            HeaderValue::from_static("company-1"),
        );
        headers.insert("x-erpx-context-user", HeaderValue::from_static("user-1"));
        headers
    }

    fn read_request<'a>(
        headers: &'a HeaderMap,
        kind: ProjectsCatchallReadKind<'a>,
    ) -> ProjectsCatchallReadRequest<'a> {
        ProjectsCatchallReadRequest {
            host: "acme.jesadakorn.com",
            holding_slug: "acme",
            headers,
            kind,
        }
    }

    fn command_request<'a>(
        headers: &'a HeaderMap,
        kind: ProjectsCatchallCommandKind,
        project_id: Option<&'a str>,
        record_id: Option<&'a str>,
        input: &'a Value,
    ) -> ProjectsCatchallCommandRequest<'a> {
        ProjectsCatchallCommandRequest {
            host: "acme.jesadakorn.com",
            holding_slug: "acme",
            headers,
            kind,
            project_id,
            record_id,
            key: "key-1",
            input,
        }
    }

    #[tokio::test]
    async fn detail_assembles_in_ts_order() {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(&log, false);
        let headers = headers();
        let value = backend
            .read(read_request(
                &headers,
                ProjectsCatchallReadKind::Detail("project-1"),
            ))
            .await
            .unwrap();
        assert_eq!(value["project"]["id"], "project-1");
        assert_eq!(value["members"][0]["user_id"], "user-1");
        assert_eq!(value["members"][1]["user_id"], "user-2");
        assert_eq!(value["tasks"][0]["id"], "task-1");
        assert_eq!(
            log.lock().unwrap().as_slice(),
            ["read_project:", "members:", "tasks", "read_project:"]
        );
    }

    #[tokio::test]
    async fn detail_without_user_header_still_delegates_with_empty_user() {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(&log, false);
        let mut ui_headers = HeaderMap::new();
        ui_headers.insert(
            "x-erpx-context-company",
            HeaderValue::from_static("company-1"),
        );
        let value = backend
            .read(read_request(
                &ui_headers,
                ProjectsCatchallReadKind::Detail("project-1"),
            ))
            .await
            .unwrap();
        assert_eq!(value["project"]["id"], "project-1");
        assert_eq!(
            log.lock().unwrap().as_slice(),
            ["read_project:", "members:", "tasks", "read_project:"]
        );
    }

    #[tokio::test]
    async fn detail_failure_stops_before_members_and_tasks() {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(&log, true);
        let headers = headers();
        let error = backend
            .read(read_request(
                &headers,
                ProjectsCatchallReadKind::Detail("project-1"),
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PROJECT_NOT_FOUND");
        assert_eq!(log.lock().unwrap().as_slice(), ["read_project:"]);
    }

    #[tokio::test]
    async fn detail_revoked_before_assembly_returns_no_data() {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let backend = backend_with(&log, false, true, None);
        let headers = headers();
        let error = backend
            .read(read_request(
                &headers,
                ProjectsCatchallReadKind::Detail("project-1"),
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PROJECT_NOT_FOUND");
        assert_eq!(
            log.lock().unwrap().as_slice(),
            ["read_project:", "members:", "tasks", "read_project:"]
        );
    }

    #[tokio::test]
    async fn detail_changed_during_assembly_returns_no_data() {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let backend = backend_with(&log, false, false, Some(3));
        let headers = headers();
        let error = backend
            .read(read_request(
                &headers,
                ProjectsCatchallReadKind::Detail("project-1"),
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PROJECTS_CATCHALL_UNAVAILABLE");
        assert_eq!(
            log.lock().unwrap().as_slice(),
            ["read_project:", "members:", "tasks", "read_project:"]
        );
    }

    #[tokio::test]
    async fn list_milestones_and_worklogs_delegate() {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(&log, false);
        let headers = headers();
        let list = backend
            .read(read_request(&headers, ProjectsCatchallReadKind::List))
            .await
            .unwrap();
        assert_eq!(list[0]["id"], "project-1");
        let milestones = backend
            .read(read_request(
                &headers,
                ProjectsCatchallReadKind::Milestones("project-1"),
            ))
            .await
            .unwrap();
        assert_eq!(milestones[0]["id"], "milestone-1");
        assert_eq!(milestones[0]["due_at"], 1798833845);
        let work_logs = backend
            .read(read_request(
                &headers,
                ProjectsCatchallReadKind::WorkLogs("project-1"),
            ))
            .await
            .unwrap();
        assert_eq!(work_logs[0]["id"], "log-1");
        assert_eq!(
            log.lock().unwrap().as_slice(),
            ["list", "list_milestones", "actual_rows:project-1:false"]
        );
    }

    #[tokio::test]
    async fn commands_parse_normalize_and_unwrap_receipts() {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(&log, false);
        let headers = headers();

        let input = json!({"title": "  Alpha  ", "memberUserIds": ["user-2"]});
        let value = backend
            .command(command_request(
                &headers,
                ProjectsCatchallCommandKind::ProjectSave,
                None,
                None,
                &input,
            ))
            .await
            .unwrap();
        assert_eq!(value, json!({"id": "project-1", "version": 3}));

        let input = json!({
            "title": "Kickoff",
            "dueAt": "2027-01-02T03:04:05+07:00",
            "ownerUserId": "user-1"
        });
        backend
            .command(command_request(
                &headers,
                ProjectsCatchallCommandKind::MilestoneSave,
                Some("project-1"),
                None,
                &input,
            ))
            .await
            .unwrap();

        let input = json!({"action": "start", "expectedVersion": 1, "reason": "begin"});
        let value = backend
            .command(command_request(
                &headers,
                ProjectsCatchallCommandKind::MilestoneTransition,
                Some("project-1"),
                Some("milestone-1"),
                &input,
            ))
            .await
            .unwrap();
        assert_eq!(value["state"], "in_progress");

        let input = json!({"workDate": " 2027-01-02 ", "minutes": 60});
        backend
            .command(command_request(
                &headers,
                ProjectsCatchallCommandKind::WorkLogSave,
                Some("project-1"),
                None,
                &input,
            ))
            .await
            .unwrap();

        let input = json!({"action": "approve", "expectedVersion": 2, "reason": " looked fine "});
        let value = backend
            .command(command_request(
                &headers,
                ProjectsCatchallCommandKind::WorkLogReview,
                Some("project-1"),
                Some("log-1"),
                &input,
            ))
            .await
            .unwrap();
        assert_eq!(value["state"], "approved");

        assert_eq!(
            log.lock().unwrap().as_slice(),
            [
                "save:-:key-1:Alpha:1:1",
                "msave:project-1:-:1798833845000:1:false:Milestone details reviewed by the project owner.",
                "mtrans:project-1:milestone-1:start:1",
                "wlog-save:project-1:2027-01-02:60",
                "wlog-decide:project-1:log-1:approve:looked fine",
            ]
        );
    }

    #[tokio::test]
    async fn parse_context_and_id_failures_never_reach_backends() {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(&log, false);
        let headers = headers();

        // Unknown field: the typed body rejects before the backend runs.
        let input = json!({"title": "Alpha", "bogus": 1});
        let error = backend
            .command(command_request(
                &headers,
                ProjectsCatchallCommandKind::ProjectSave,
                None,
                None,
                &input,
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PROJECTS_REQUEST_INVALID");

        // Bad due time: the sibling milestone body conversion owns the error.
        let input = json!({
            "title": "Kickoff",
            "dueAt": "tomorrow",
            "ownerUserId": "user-1"
        });
        let error = backend
            .command(command_request(
                &headers,
                ProjectsCatchallCommandKind::MilestoneSave,
                Some("project-1"),
                None,
                &input,
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PROJECT_MILESTONE_INVALID");

        // Transition without the ids the router guarantees is refused here.
        let input = json!({"action": "start", "expectedVersion": 1, "reason": "begin"});
        let error = backend
            .command(command_request(
                &headers,
                ProjectsCatchallCommandKind::MilestoneTransition,
                None,
                None,
                &input,
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PROJECTS_REQUEST_INVALID");

        // Missing context headers fail reads before any delegation.
        let bare = HeaderMap::new();
        let error = backend
            .read(read_request(&bare, ProjectsCatchallReadKind::List))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PROJECTS_REQUEST_INVALID");

        // Duplicate context header is ambiguous, like the sibling transports.
        let mut duplicate = headers.clone();
        duplicate.append(
            "x-erpx-context-company",
            HeaderValue::from_static("company-2"),
        );
        let error = backend
            .read(read_request(&duplicate, ProjectsCatchallReadKind::List))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PROJECTS_REQUEST_INVALID");

        assert!(log.lock().unwrap().is_empty());
    }
}
