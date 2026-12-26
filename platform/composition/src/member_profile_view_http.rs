//! Composition for the native Organization member-profile view read.
//! Account session and current Work context are resolved by the authorizer;
//! foreign owner facts (identity membership/account, People Payroll Work,
//! Collaboration posts) execute here on the caller's units through the
//! owners' pinned read plans, mirroring the retained TypeScript adapters
//! (`profile-membership.ts`, `profile-account.ts`, `profile-work.ts`,
//! `profile-posts.ts`, `social-home.ts` postViews). Ordering and presentation
//! stay in `erpx-organization-server`; no business rules live here.
use crate::business_http::BusinessScopeSlugs;
use erpx_collaboration_server::public::beta_reads::assemble_post_view;
use erpx_collaboration_server::public::notification_statement::{
    NotificationStatementInput, plan_values_statement,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    control_read_plan::plan,
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_organization_server::public::member_profile_view::{
    MemberProfileViewFuture, MemberProfileViewHttpBackend, MemberProfileViewHttpFuture,
    MemberProfileViewHttpRequest, MemberProfileViewHttpTarget, MemberProfileViewPorts,
    PgMemberProfileView, ProfileAccountFact, ProfilePostFact, ProfilePostIdFact, ProfileRow,
    ProfileViewActor, ProfileWorkFact, encode_uri_component, member_profile_view,
    member_profile_view_router as organization_member_profile_view_router,
};
use erpx_people_payroll_server::public::native_read_sql::{RD_PROFILE_WORK_MEMBER, read_statement};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use serde_json::{Value, json};
use sqlx::{Column as _, PgConnection, Row as _};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORGANIZATION_MEMBER_PROFILE_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_MEMBER_PROFILE_UNAVAILABLE",
        "The member profile view is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Translate registry `?` placeholders to sqlx `$n` (beta_pg precedent).
fn renumber(literal: &str) -> String {
    let mut next = 0usize;
    literal
        .chars()
        .map(|c| {
            if c == '?' {
                next += 1;
                format!("${next}")
            } else {
                c.to_string()
            }
        })
        .collect()
}

fn planned(kind: &str, values: Vec<Value>) -> Result<(String, Vec<Value>), BusinessError> {
    let input = NotificationStatementInput {
        company_id: String::new(),
        user_id: "member-profile-view".into(),
        record_type: "member-profile-view".into(),
        record_id: kind.into(),
        record_version: 1,
        message: "member-profile-view".into(),
        now: 1,
        idempotency_key: "member-profile-view".into(),
        cte_prefix: Some(String::new()),
        runtime_predicate: Some("TRUE".into()),
        values_json: Some(serde_json::to_string(&values).map_err(|_| unavailable())?),
        ..Default::default()
    };
    match plan_values_statement(kind, &input) {
        Some(Ok(statement)) => Ok((renumber(&statement.sql), statement.values)),
        _ => Err(unavailable()),
    }
}

fn row_value(row: &sqlx::postgres::PgRow) -> Value {
    let mut map = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value: Value = row
            .try_get::<Value, _>(name)
            .or_else(|_| row.try_get::<String, _>(name).map(Value::String))
            .or_else(|_| row.try_get::<i64, _>(name).map(|n| json!(n)))
            .or_else(|_| row.try_get::<bool, _>(name).map(Value::Bool))
            .unwrap_or(Value::Null);
        map.insert(name.to_owned(), value);
    }
    Value::Object(map)
}

async fn planned_rows(
    connection: &mut PgConnection,
    kind: &str,
    values: Vec<Value>,
) -> Result<Vec<Value>, BusinessError> {
    let (sql, values) = planned(kind, values)?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for value in &values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Number(number) => match number.as_i64() {
                Some(int) => query.bind(int),
                None => query.bind(number.as_f64().unwrap_or_default()),
            },
            Value::Bool(flag) => query.bind(*flag),
            _ => query.bind(Option::<String>::None),
        };
    }
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(rows.iter().map(row_value).collect())
}

#[derive(Clone, Copy)]
struct MemberProfileViewSources;

impl HoldingWorkSourcePreparation for MemberProfileViewSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct MemberProfileViewConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl MemberProfileViewConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }
}

/// Owner fact ports on the authorizer Holding unit; the account fact reads
/// the Control pool, exactly as the retained adapters split the units.
struct PgMemberProfileViewPorts<'c> {
    connection: &'c mut PgConnection,
    control_pool: DatabasePool,
    company_id: String,
    actor_user_id: String,
    assignment_id: Option<String>,
    branch_id: Option<String>,
    department_id: Option<String>,
    now: i64,
}

async fn task_facts(
    connection: &mut PgConnection,
    company_id: &str,
    task_id: &str,
) -> Result<Option<Value>, BusinessError> {
    let row = sqlx::query("SELECT id,state FROM staff_tasks WHERE id=$1 AND company_id=$2")
        .bind(task_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(row.as_ref().map(row_value))
}

/// Mirrors the beta_pg linked-source projection on owner tables: staff task
/// and project facts resolve id/title/version in the actor Company, PMS
/// sources by record existence; anything else is unavailable, never invented.
async fn linked_source(connection: &mut PgConnection, company_id: &str, source: &Value) -> Value {
    let kind = source
        .get("source_kind")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let id = source
        .get("source_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let missing = json!({"kind": kind, "available": false});
    match kind.as_str() {
        "staff_task" => {
            let row = sqlx::query(
                "SELECT id,title,version FROM staff_tasks WHERE id=$1 AND company_id=$2",
            )
            .bind(id.as_str())
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await
            .ok()
            .flatten();
            match row.as_ref().map(row_value) {
                Some(found) => json!({
                    "kind": kind,
                    "available": true,
                    "id": found["id"],
                    "title": found["title"],
                    "sourceKind": "staff_task",
                    "version": found["version"],
                    "label": "Task",
                    "href": format!("/staff-tasks/{}", encode_uri_component(&id)),
                }),
                None => missing,
            }
        }
        "staff_project" => {
            let row = sqlx::query(
                "SELECT id,title,version FROM staff_projects WHERE id=$1 AND company_id=$2",
            )
            .bind(id.as_str())
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await
            .ok()
            .flatten();
            match row.as_ref().map(row_value) {
                Some(found) => json!({
                    "kind": kind,
                    "available": true,
                    "id": found["id"],
                    "title": found["title"],
                    "sourceKind": "staff_project",
                    "version": found["version"],
                    "label": "Project",
                    "href": format!("/projects/{}", encode_uri_component(&id)),
                }),
                None => missing,
            }
        }
        "pms_record" => {
            let found = sqlx::query_scalar::<_, String>(
                "SELECT id FROM pms_records WHERE id=$1 AND company_id=$2",
            )
            .bind(id.as_str())
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await
            .map(|row| row.is_some())
            .unwrap_or(false);
            if found {
                json!({"kind": kind, "available": true, "id": id})
            } else {
                missing
            }
        }
        _ => missing,
    }
}

impl MemberProfileViewPorts for PgMemberProfileViewPorts<'_> {
    /// `pc_active_holding_profile_member` on the Holding unit
    /// (`identity-access` control_read_plan; binds `[userId, now x4]`).
    fn active_member<'a>(
        &'a mut self,
        user_id: &'a str,
        now: i64,
    ) -> MemberProfileViewFuture<'a, bool> {
        Box::pin(async move {
            let plan = plan(
                "pc_active_holding_profile_member",
                &[
                    json!(user_id),
                    json!(now),
                    json!(now),
                    json!(now),
                    json!(now),
                ],
            )
            .map_err(|_| unavailable())?;
            let sql = renumber(plan.sql);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(user_id)
                .bind(now)
                .bind(now)
                .bind(now)
                .bind(now)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    /// `pc_profile_account_user` on the Control unit (`[userId]`).
    fn account<'a>(
        &'a mut self,
        user_id: &'a str,
    ) -> MemberProfileViewFuture<'a, Option<ProfileAccountFact>> {
        Box::pin(async move {
            let plan =
                plan("pc_profile_account_user", &[json!(user_id)]).map_err(|_| unavailable())?;
            let sql = renumber(plan.sql);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(user_id)
                .fetch_optional(self.control_pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(Some(ProfileAccountFact {
                    id: row.try_get("id").map_err(|_| unavailable())?,
                    name: row.try_get("name").map_err(|_| unavailable())?,
                })),
                None => Ok(None),
            }
        })
    }

    /// Organization-owned registry read on the Holding unit.
    fn profile<'a>(
        &'a mut self,
        user_id: &'a str,
    ) -> MemberProfileViewFuture<'a, Option<ProfileRow>> {
        Box::pin(async move {
            PgMemberProfileView::new(&mut *self.connection)
                .profile_row(user_id)
                .await
        })
    }

    /// `people_payroll_rd_profile_work_member` on the Holding unit
    /// (`[userId, userId]`, people-payroll native_read_sql).
    fn work<'a>(
        &'a mut self,
        user_id: &'a str,
    ) -> MemberProfileViewFuture<'a, Vec<ProfileWorkFact>> {
        Box::pin(async move {
            let statement = read_statement(RD_PROFILE_WORK_MEMBER).ok_or_else(unavailable)?;
            let sql = renumber(statement.sql);
            let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(user_id)
                .bind(user_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let mut facts = Vec::new();
            for row in &rows {
                facts.push(ProfileWorkFact {
                    company_name: row.try_get("company_name").map_err(|_| unavailable())?,
                    job_title: row.try_get("job_title").map_err(|_| unavailable())?,
                });
            }
            Ok(facts)
        })
    }

    /// Collaboration owner read `profile_posts_{scope}[_assignment]`
    /// (notification_statement registry; binds `[authorId, companyId,
    /// actorUserId, now, now, (assignmentId), scope..., before x3,
    /// beforeId x2]`), exactly as TS `memberProfilePostIds` +
    /// `socialPostScope`. Typed binds keep the nullable cursor binds
    /// `bigint`/`text` instead of the generic Value binder.
    fn post_ids<'a>(
        &'a mut self,
        user_id: &'a str,
        before: Option<i64>,
        before_id: Option<&'a str>,
    ) -> MemberProfileViewFuture<'a, Vec<ProfilePostIdFact>> {
        Box::pin(async move {
            let department = self.department_id.is_some();
            let kind = match (department, self.assignment_id.is_some()) {
                (true, true) => "profile_posts_department_assignment",
                (true, false) => "profile_posts_department",
                (false, true) => "profile_posts_branch_assignment",
                (false, false) => "profile_posts_branch",
            };
            let mut values: Vec<Value> = vec![
                json!(user_id),
                json!(self.company_id),
                json!(self.actor_user_id),
                json!(self.now),
                json!(self.now),
            ];
            if let Some(assignment_id) = &self.assignment_id {
                values.push(json!(assignment_id));
            }
            if department {
                values.push(json!(self.department_id));
                values.push(json!(self.branch_id));
            } else {
                values.push(json!(self.branch_id));
                values.push(json!(self.branch_id));
            }
            values.extend([
                json!(before),
                json!(before),
                json!(before),
                json!(before_id),
                json!(before_id),
            ]);
            let (sql, _) = planned(kind, values)?;
            let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
            query = query
                .bind(user_id)
                .bind(self.company_id.as_str())
                .bind(self.actor_user_id.as_str())
                .bind(self.now)
                .bind(self.now);
            if let Some(assignment_id) = &self.assignment_id {
                query = query.bind(assignment_id.as_str());
            }
            if department {
                query = query
                    .bind(self.department_id.as_deref())
                    .bind(self.branch_id.as_deref());
            } else {
                query = query
                    .bind(self.branch_id.as_deref())
                    .bind(self.branch_id.as_deref());
            }
            query = query
                .bind(before)
                .bind(before)
                .bind(before)
                .bind(before_id)
                .bind(before_id);
            let rows = query
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let mut facts = Vec::new();
            for row in &rows {
                facts.push(ProfilePostIdFact {
                    id: row.try_get("id").map_err(|_| unavailable())?,
                });
            }
            Ok(facts)
        })
    }

    /// Collaboration `postViews` projection (social_home_* registry reads +
    /// `assemble_post_view`), mirroring beta_pg: files and tracking state are
    /// not read, AI name falls back to `AI`, and purchase/handover
    /// presentation stays omitted. Requested id order is preserved.
    fn posts<'a>(
        &'a mut self,
        ids: &'a [String],
        limit: i64,
    ) -> MemberProfileViewFuture<'a, Vec<ProfilePostFact>> {
        Box::pin(async move {
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            let assignment = self.assignment_id.clone().unwrap_or_default();
            let mut post_values: Vec<Value> = ids.iter().map(|id| json!(id)).collect();
            post_values.extend([
                json!(self.company_id),
                json!(self.actor_user_id),
                json!(self.now),
                json!(self.now),
                json!(assignment),
            ]);
            let posts = planned_rows(
                &mut *self.connection,
                "social_home_posts_by_ids",
                post_values,
            )
            .await?;
            if posts.is_empty() {
                return Ok(Vec::new());
            }
            let allowed: Vec<String> = posts
                .iter()
                .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_owned))
                .collect();
            let allowed_json = serde_json::to_string(&allowed).map_err(|_| unavailable())?;
            let comments = planned_rows(
                &mut *self.connection,
                "social_home_comments_by_posts",
                vec![json!(allowed_json), json!(limit)],
            )
            .await?;
            let counts = planned_rows(
                &mut *self.connection,
                "social_home_post_counts_by_posts",
                vec![
                    json!(self.actor_user_id),
                    json!(self.actor_user_id),
                    json!(allowed_json),
                ],
            )
            .await?;
            let origins = planned_rows(
                &mut *self.connection,
                "social_home_task_origins_by_posts",
                vec![json!(allowed_json)],
            )
            .await?;
            let replies = planned_rows(
                &mut *self.connection,
                "social_home_replies_by_posts",
                vec![json!(allowed_json)],
            )
            .await?;
            let sources = planned_rows(
                &mut *self.connection,
                "social_home_sources_by_posts",
                vec![json!(allowed_json)],
            )
            .await?;
            let company_id = self.company_id.clone();
            let mut facts = Vec::new();
            for id in ids {
                let Some(post) = posts
                    .iter()
                    .find(|row| row.get("id").and_then(Value::as_str) == Some(id.as_str()))
                else {
                    continue;
                };
                let origin = origins
                    .iter()
                    .find(|row| row.get("post_id").and_then(Value::as_str) == Some(id.as_str()))
                    .and_then(|row| {
                        row.get("task_id")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    });
                let task = match &origin {
                    Some(task_id) => {
                        task_facts(&mut *self.connection, &company_id, task_id).await?
                    }
                    None => None,
                };
                let mut linked = Vec::new();
                for source in sources
                    .iter()
                    .filter(|row| row.get("post_id").and_then(Value::as_str) == Some(id.as_str()))
                {
                    linked.push(linked_source(&mut *self.connection, &company_id, source).await);
                }
                let post_comments: Vec<Value> = comments
                    .iter()
                    .filter(|row| row.get("post_id").and_then(Value::as_str) == Some(id.as_str()))
                    .cloned()
                    .collect();
                let post_replies: Vec<Value> = replies
                    .iter()
                    .filter(|row| row.get("post_id").and_then(Value::as_str) == Some(id.as_str()))
                    .cloned()
                    .collect();
                let created_at = post.get("created_at").and_then(Value::as_i64).unwrap_or(0);
                let value = assemble_post_view(
                    post.clone(),
                    post_comments,
                    counts
                        .iter()
                        .find(|row| row.get("id").and_then(Value::as_str) == Some(id.as_str())),
                    task,
                    None,
                    post_replies,
                    linked,
                    Vec::new(),
                    "AI",
                );
                facts.push(ProfilePostFact {
                    id: id.clone(),
                    created_at,
                    value,
                });
            }
            Ok(facts)
        })
    }
}

pub struct MemberProfileViewInput<'a> {
    pub host: &'a str,
    pub proof: DeviceProof,
    pub input: HoldingWorkspaceRequest,
    pub holding_slug: String,
    pub user_id: String,
    pub before: Option<i64>,
    pub before_id: Option<String>,
}

pub struct MemberProfileViewService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: MemberProfileViewConfiguration,
    clock: Arc<C>,
    control_pool: DatabasePool,
}

impl<C: Clock + Send + Sync + 'static> MemberProfileViewService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: MemberProfileViewConfiguration,
        clock: Arc<C>,
        control_pool: DatabasePool,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            control_pool,
        }
    }

    pub fn company(&self) -> &CompanyId {
        &self.configuration.company
    }

    /// The retained route resolves a current Work context only; no named
    /// permission gates the view (the active-member fence is the policy).
    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::SelectedAssignment,
            module: None,
            destination: "organization".into(),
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
        let company = self.configuration.company.clone();
        move || {
            let request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            Ok(request)
        }
    }

    pub async fn view(
        &self,
        request: MemberProfileViewInput<'_>,
    ) -> Result<Value, Error> {
        let MemberProfileViewInput {
            host,
            proof,
            input,
            holding_slug,
            user_id,
            before,
            before_id,
        } = request;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let control_pool = self.control_pool.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(input)),
                Self::access(),
                MemberProfileViewSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let control_pool = control_pool.clone();
                    let holding_slug = holding_slug.clone();
                    let user_id = user_id.clone();
                    let before_id = before_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let workspace = current.selection().workspace();
                        let actor = ProfileViewActor {
                            holding_slug,
                            user_id: current.user_id().as_str().to_owned(),
                        };
                        let mut ports = PgMemberProfileViewPorts {
                            connection,
                            control_pool,
                            company_id: workspace.company_id.as_str().to_owned(),
                            actor_user_id: current.user_id().as_str().to_owned(),
                            assignment_id: Some(
                                current.selection().assignment().id.as_str().to_owned(),
                            ),
                            branch_id: workspace
                                .branch_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                            department_id: workspace
                                .department_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                            now: clock.now().get(),
                        };
                        let view = member_profile_view(
                            &mut ports,
                            &actor,
                            &user_id,
                            before,
                            before_id.as_deref(),
                            clock.now().get(),
                        )
                        .await?;
                        serde_json::to_value(&view).map_err(|_| unavailable().into())
                    })
                },
            )
            .await
    }
}

pub struct MemberProfileViewBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<MemberProfileViewService<C>>,
}

impl<C: Clock + Send + Sync + 'static> MemberProfileViewBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<MemberProfileViewService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> MemberProfileViewHttpBackend
    for MemberProfileViewBackend<C>
{
    fn view<'a>(
        &'a self,
        request: MemberProfileViewHttpRequest<'a>,
    ) -> MemberProfileViewHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .view(MemberProfileViewInput {
                    host: request.host,
                    proof,
                    input: selection,
                    holding_slug: request.holding_slug.to_owned(),
                    user_id: request.user_id.to_owned(),
                    before: request.before,
                    before_id: request.before_id.map(str::to_owned),
                })
                .await
                .map_err(business)
        })
    }
}

/// Build the owner router bound to a backend; the lead mounts the result.
pub fn member_profile_view_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    backend: Arc<dyn MemberProfileViewHttpBackend>,
) -> Result<Router, BusinessError> {
    organization_member_profile_view_router(vec![MemberProfileViewHttpTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        backend,
    }])
}
