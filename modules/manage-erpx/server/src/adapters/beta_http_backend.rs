//! Production Postgres backend for [`beta_http`](super::beta_http)'s
//! `BetaHttpBackend` port: `GET beta/meta`, `GET beta/suggestions`,
//! `POST beta/agent-replies/{id}` (and the router's `GET beta/home`
//! commands behind an optional port, see below).
//!
//! Parity sources are the TS `betaHandler("beta")` branches in
//! `application/api.ts`: `meta` assembles branches + audience options +
//! staff people + post drafts + tasks (in that order) and projects them
//! through the router's `assemble_meta`; `suggestions` is
//! `textSuggestions(actor, trigger, q, cookie)`; `agent-replies/{id}` is
//! `retryAgentReply(actor, id, key)` answering the commit result `{id}`.
//! Transport (query parsing, `betaBody` order, Idempotency-Key rule,
//! envelope) already lives in the router; this adapter executes facts.
//!
//! Fact ownership: the meta branch list is the one read this crate
//! executes itself — the byte-identical organization registry literal
//! `org_read_active_branches` (`organization_owner_write.rs`), following
//! the `beta_catchall` precedent of executing registry literals
//! owner-locally. Every other fact is owned by collaboration or
//! operations, so it stays behind a composition port trait below and
//! fails closed with its own `*_PORT_UNAVAILABLE` code when unbound
//! (the `beta_catchall` pattern) instead of inventing facts. The lead
//! binds the ports from the owner crates at composition time; the
//! binding candidates are named in the lane report.
//!
//! Session authority follows the sibling owner routers: the
//! gateway-validated `x-erpx-context-company`/`x-erpx-context-user`
//! pair is required, `x-erpx-context-assignment` and the
//! `x-erpx-workspace-branch`/`x-erpx-workspace-department` slugs are
//! optional (collaboration `beta_actor` precedent). The TS `cookie`
//! argument to suggestions/retry is forwarded to the port verbatim; the
//! gateway context headers, not the cookie, are the authority here.
//!
//! `meta.handoffContext.base` mirrors TS
//! `workspaceBase(publicScope(actor))` without `canonicalUiHref`
//! rewriting (the router already leaves href rewriting to
//! composition/gateway): department slug -> branch+department path,
//! branch slug -> branch path, otherwise the holding path. The scope
//! kind itself has no context header, so presence of the slugs drives
//! the derivation; composition may pin an exact base with
//! [`PgBetaHttpBackend::with_workspace_base`].
//!
//! `home` note: the router also serves `GET beta/home`, which the
//! collaboration `beta_router` already serves mounted with
//! `PgBetaBackend`. Merging both routers panics on the duplicate path,
//! so the lead must drop the home route from one side (see lane
//! report). Until then this backend answers home commands only when
//! the home port is bound (a composition adapter over
//! `PgBetaBackend::home`); unbound it fails closed rather than
//! duplicating the feed SQL.
use super::beta_http::{
    BetaHttpBackend, BetaHttpCommand, BetaHttpFuture, BetaHttpRequest, BetaHttpResponse,
};
use crate::adapters::native_lane_34::domain::valid_company_id;
use crate::domain::beta_feed::BetaHomeFilter;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::Row;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const COOKIE: HeaderName = HeaderName::from_static("cookie");

/// Organization registry kind `org_read_active_branches`
/// (`organization_owner_write.rs`), `?` form translated to `$n`:
/// binds `[company_id, branch_id, branch_id]`.
pub(crate) const BRANCHES_SQL: &str = "SELECT id,display_name FROM organization_nodes WHERE kind='branch' AND company_id=$1 AND status='active' AND ($2::text IS NULL OR id=$3)";

pub type BetaHttpPortFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Gateway-validated actor for one beta request. `branch_id` /
/// `department_id` carry the workspace header values verbatim
/// (collaboration `BetaActor` precedent); the TS equivalents are the
/// session scope's node ids/slugs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BetaHttpActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

fn invalid_request() -> BusinessError {
    BusinessError::invalid(
        "MANAGE_ERPX_BETA_HTTP_REQUEST_INVALID",
        "Use a bounded Company, user and registered Holding target.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANAGE_ERPX_BETA_HTTP_UNAVAILABLE",
        "The native Manage ERPX beta service is unavailable.",
    )
}

fn port_unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn unique_str(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_request());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_request()))
        .transpose()
}

/// Resolve the actor from gateway context headers. Company and user are
/// required bounded ids (the `beta_catchall`/`beta_uploads` rule);
/// assignment, branch and department are optional unique headers.
pub fn beta_http_actor(headers: &HeaderMap) -> Result<BetaHttpActor, BusinessError> {
    let company_id = unique_str(headers, CONTEXT_COMPANY)?
        .filter(|value| valid_company_id(value))
        .ok_or_else(invalid_request)?
        .to_owned();
    let user_id = unique_str(headers, CONTEXT_USER)?
        .filter(|value| valid_company_id(value))
        .ok_or_else(invalid_request)?
        .to_owned();
    Ok(BetaHttpActor {
        company_id,
        user_id,
        assignment_id: unique_str(headers, CONTEXT_ASSIGNMENT)?.map(str::to_owned),
        branch_id: unique_str(headers, CONTEXT_BRANCH)?.map(str::to_owned),
        department_id: unique_str(headers, CONTEXT_DEPARTMENT)?.map(str::to_owned),
    })
}

/// `encodeURIComponent` equivalent for one path segment (unreserved set
/// passes through; everything else is uppercase percent-encoding).
fn encode_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// TS `workspaceBase(publicScope(actor))` (holding/branch/department
/// kinds; the platform kind never reaches this holding router).
pub fn workspace_base(holding_slug: &str, actor: &BetaHttpActor) -> String {
    let holding = format!("/holdings/{}", encode_segment(holding_slug));
    match (&actor.department_id, &actor.branch_id) {
        (Some(department), Some(branch)) => format!(
            "{holding}/branches/{}/departments/{}",
            encode_segment(branch),
            encode_segment(department)
        ),
        (Some(department), None) => {
            format!("{holding}/departments/{}", encode_segment(department))
        }
        (None, Some(branch)) => format!("{holding}/branches/{}", encode_segment(branch)),
        (None, None) => holding,
    }
}

/// Meta branches read: `[{id, display_name}]` for the actor Company,
/// windowed to the actor branch when present (TS
/// `branches(companyId, branchId, branchId)`).
pub trait BetaBranchesPort: Send + Sync {
    fn branches<'a>(
        &'a self,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> BetaHttpPortFuture<'a, Vec<Value>>;
}

/// Collaboration `socialAudienceOptions(actor)`: returns
/// `(audiences, projects)` verbatim.
pub trait BetaAudiencePort: Send + Sync {
    fn audience_options<'a>(
        &'a self,
        actor: &'a BetaHttpActor,
    ) -> BetaHttpPortFuture<'a, (Value, Value)>;
}

/// Operations `staffPeople(companyId)` rows
/// (`{user_id, legal_name, branch_id}`; the router projects them).
pub trait BetaStaffPeoplePort: Send + Sync {
    fn staff_people<'a>(&'a self, company: &'a str) -> BetaHttpPortFuture<'a, Vec<Value>>;
}

/// Collaboration post drafts for the actor (`postDrafts(userId,
/// companyId)`), verbatim array.
pub trait BetaPostDraftsPort: Send + Sync {
    fn post_drafts<'a>(&'a self, actor: &'a BetaHttpActor) -> BetaHttpPortFuture<'a, Value>;
}

/// Operations `listTasks(actor)`, verbatim array.
pub trait BetaTaskListPort: Send + Sync {
    fn list_tasks<'a>(&'a self, actor: &'a BetaHttpActor) -> BetaHttpPortFuture<'a, Value>;
}

/// Collaboration `textSuggestions(actor, trigger, q, cookie)`,
/// verbatim array. The port owns the clock binds internally.
pub trait BetaSuggestionsPort: Send + Sync {
    fn suggestions<'a>(
        &'a self,
        actor: &'a BetaHttpActor,
        trigger: &'a str,
        q: &'a str,
        cookie: Option<&'a str>,
    ) -> BetaHttpPortFuture<'a, Value>;
}

/// Collaboration `retryAgentReply(actor, id, key)`; returns the TS
/// commit result (`{id}`) verbatim.
pub trait BetaAgentReplyRetryPort: Send + Sync {
    fn retry_agent_reply<'a>(
        &'a self,
        actor: &'a BetaHttpActor,
        id: &'a str,
        key: &'a str,
    ) -> BetaHttpPortFuture<'a, Value>;
}

/// Collaboration home feed/post view (TS `homePosts`/`postView` via
/// `PgBetaBackend::home`). Bound only if composition chooses this
/// router as the home owner; see the module docs.
pub trait BetaHomePort: Send + Sync {
    fn home_feed<'a>(
        &'a self,
        actor: &'a BetaHttpActor,
        filter: &'a BetaHomeFilter,
    ) -> BetaHttpPortFuture<'a, Value>;
    fn home_post_view<'a>(
        &'a self,
        actor: &'a BetaHttpActor,
        id: &'a str,
    ) -> BetaHttpPortFuture<'a, Value>;
}

/// Postgres branches read executing the organization registry literal.
#[derive(Clone)]
pub struct PgBetaBranches {
    pool: DatabasePool,
}

impl PgBetaBranches {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl BetaBranchesPort for PgBetaBranches {
    fn branches<'a>(
        &'a self,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> BetaHttpPortFuture<'a, Vec<Value>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let branch = branch.map(str::to_owned);
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let branch = branch.clone();
                Box::pin(async move {
                    let rows = sqlx::query(BRANCHES_SQL)
                        .bind(company.as_str())
                        .bind(branch.as_deref())
                        .bind(branch.as_deref())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let mut branches = Vec::with_capacity(rows.len());
                    for row in &rows {
                        branches.push(json!({
                            "id": row.try_get::<String, _>("id").map_err(|_| unavailable())?,
                            "display_name": row
                                .try_get::<String, _>("display_name")
                                .map_err(|_| unavailable())?,
                        }));
                    }
                    Ok(branches)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

/// Facts object for the router's `assemble_meta`: handoff context first
/// (TS `meta` assembly order), then the owner facts verbatim.
#[allow(clippy::too_many_arguments)]
fn meta_facts(
    actor: &BetaHttpActor,
    base: &str,
    branches: Vec<Value>,
    audiences: Value,
    projects: Value,
    people: Vec<Value>,
    drafts: Value,
    tasks: Value,
) -> Value {
    json!({
        "companyId": actor.company_id.as_str(),
        "userId": actor.user_id.as_str(),
        "assignmentId": actor.assignment_id.as_deref(),
        "base": base,
        "people": people,
        "branches": branches,
        "audiences": audiences,
        "projects": projects,
        "drafts": drafts,
        "tasks": tasks,
    })
}

/// Production [`BetaHttpBackend`]: branches execute owner-locally;
/// collaboration/operations facts delegate to composition ports and
/// fail closed with named codes while a port is unbound.
pub struct PgBetaHttpBackend {
    branches: Arc<dyn BetaBranchesPort>,
    audience: Option<Arc<dyn BetaAudiencePort>>,
    people: Option<Arc<dyn BetaStaffPeoplePort>>,
    drafts: Option<Arc<dyn BetaPostDraftsPort>>,
    tasks: Option<Arc<dyn BetaTaskListPort>>,
    suggestions: Option<Arc<dyn BetaSuggestionsPort>>,
    agent_reply: Option<Arc<dyn BetaAgentReplyRetryPort>>,
    home: Option<Arc<dyn BetaHomePort>>,
    base: Option<String>,
}

impl PgBetaHttpBackend {
    /// Branches only: `meta` fails closed on the first absent
    /// cross-owner port, suggestions/agent-replies/home fail closed.
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            branches: Arc::new(PgBetaBranches::new(pool)),
            audience: None,
            people: None,
            drafts: None,
            tasks: None,
            suggestions: None,
            agent_reply: None,
            home: None,
            base: None,
        }
    }

    /// Full `meta` assembly with every cross-owner port bound by
    /// composition from its owner crate.
    pub fn with_meta_ports(
        pool: DatabasePool,
        audience: Arc<dyn BetaAudiencePort>,
        people: Arc<dyn BetaStaffPeoplePort>,
        drafts: Arc<dyn BetaPostDraftsPort>,
        tasks: Arc<dyn BetaTaskListPort>,
    ) -> Self {
        Self {
            audience: Some(audience),
            people: Some(people),
            drafts: Some(drafts),
            tasks: Some(tasks),
            ..Self::new(pool)
        }
    }

    pub fn with_owner_ports(pool: DatabasePool) -> Self {
        Self {
            audience: Some(Arc::new(
                super::beta_http_owners::PgBetaAudience::new(pool.clone()),
            )),
            people: Some(Arc::new(
                super::beta_http_owners::PgBetaStaffPeople::new(pool.clone()),
            )),
            drafts: Some(Arc::new(
                super::beta_http_owners::PgBetaPostDrafts::new(pool.clone()),
            )),
            tasks: Some(Arc::new(
                super::beta_http_owners::PgBetaTaskList::new(pool.clone()),
            )),
            agent_reply: Some(Arc::new(
                super::beta_http_owners::PgBetaAgentRetry::new(pool.clone()),
            )),
            suggestions: Some(Arc::new(
                super::beta_http_owners::PgBetaSuggestions::new(pool.clone()),
            )),
            ..Self::new(pool)
        }
    }

    /// Bind the collaboration text-suggestions port.
    pub fn with_suggestions_port(mut self, port: Arc<dyn BetaSuggestionsPort>) -> Self {
        self.suggestions = Some(port);
        self
    }

    /// Bind the collaboration agent-reply retry port.
    pub fn with_agent_reply_port(mut self, port: Arc<dyn BetaAgentReplyRetryPort>) -> Self {
        self.agent_reply = Some(port);
        self
    }

    /// Bind the collaboration home port (see module docs on the
    /// `beta/home` duplicate route).
    pub fn with_home_port(mut self, port: Arc<dyn BetaHomePort>) -> Self {
        self.home = Some(port);
        self
    }

    /// Pin `handoffContext.base` verbatim for every actor on this
    /// backend. Values not starting with `/` or over 200 chars are
    /// ignored (the derived holding/branch/department base applies).
    pub fn with_workspace_base(mut self, base: String) -> Self {
        if base.starts_with('/') && base.chars().count() <= 200 {
            self.base = Some(base);
        }
        self
    }
}

impl BetaHttpBackend for PgBetaHttpBackend {
    fn execute<'a>(&'a self, request: BetaHttpRequest<'a>) -> BetaHttpFuture<'a, BetaHttpResponse> {
        Box::pin(async move {
            let actor = beta_http_actor(request.headers)?;
            let data = match &request.command {
                BetaHttpCommand::Meta => {
                    // TS order: branches, audience options, staff
                    // people, post drafts, tasks.
                    let branches = self
                        .branches
                        .branches(&actor.company_id, actor.branch_id.as_deref())
                        .await?;
                    let audience = self.audience.as_ref().ok_or_else(|| {
                        port_unavailable(
                            "BETA_META_AUDIENCE_PORT_UNAVAILABLE",
                            "The native beta meta audience fact is unavailable.",
                        )
                    })?;
                    let (audiences, projects) = audience.audience_options(&actor).await?;
                    let people_port = self.people.as_ref().ok_or_else(|| {
                        port_unavailable(
                            "BETA_META_PEOPLE_PORT_UNAVAILABLE",
                            "The native beta meta people fact is unavailable.",
                        )
                    })?;
                    let people = people_port.staff_people(&actor.company_id).await?;
                    let drafts_port = self.drafts.as_ref().ok_or_else(|| {
                        port_unavailable(
                            "BETA_META_DRAFTS_PORT_UNAVAILABLE",
                            "The native beta meta drafts fact is unavailable.",
                        )
                    })?;
                    let drafts = drafts_port.post_drafts(&actor).await?;
                    let tasks_port = self.tasks.as_ref().ok_or_else(|| {
                        port_unavailable(
                            "BETA_META_TASKS_PORT_UNAVAILABLE",
                            "The native beta meta tasks fact is unavailable.",
                        )
                    })?;
                    let tasks = tasks_port.list_tasks(&actor).await?;
                    let base = self
                        .base
                        .clone()
                        .unwrap_or_else(|| workspace_base(request.holding_slug, &actor));
                    meta_facts(
                        &actor, &base, branches, audiences, projects, people, drafts, tasks,
                    )
                }
                BetaHttpCommand::Suggestions { trigger, q } => {
                    let port = self.suggestions.as_ref().ok_or_else(|| {
                        port_unavailable(
                            "BETA_SUGGESTIONS_PORT_UNAVAILABLE",
                            "The native beta suggestions service is unavailable.",
                        )
                    })?;
                    // TS `headers.get('cookie')` combines repeated
                    // values with ", "; mirror that here.
                    let cookies: Vec<&str> = request
                        .headers
                        .get_all(COOKIE)
                        .iter()
                        .filter_map(|value| value.to_str().ok())
                        .collect();
                    let cookie = if cookies.is_empty() {
                        None
                    } else {
                        Some(cookies.join(", "))
                    };
                    port.suggestions(&actor, trigger, q, cookie.as_deref())
                        .await?
                }
                BetaHttpCommand::AgentReplyRetry { id, key } => {
                    let port = self.agent_reply.as_ref().ok_or_else(|| {
                        port_unavailable(
                            "BETA_AGENT_REPLY_PORT_UNAVAILABLE",
                            "The native beta agent reply service is unavailable.",
                        )
                    })?;
                    port.retry_agent_reply(&actor, id, key).await?
                }
                BetaHttpCommand::HomeFeed { filter } => {
                    let port = self.home.as_ref().ok_or_else(|| {
                        port_unavailable(
                            "BETA_HOME_PORT_UNAVAILABLE",
                            "The native beta home service is unavailable.",
                        )
                    })?;
                    port.home_feed(&actor, filter).await?
                }
                BetaHttpCommand::HomePostView { id } => {
                    let port = self.home.as_ref().ok_or_else(|| {
                        port_unavailable(
                            "BETA_HOME_PORT_UNAVAILABLE",
                            "The native beta home service is unavailable.",
                        )
                    })?;
                    port.home_post_view(&actor, id).await?
                }
            };
            Ok(BetaHttpResponse { data })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderValue, serve};
    use std::sync::Mutex;

    type Seen = Arc<Mutex<Vec<String>>>;

    fn seen() -> Seen {
        Arc::new(Mutex::new(Vec::new()))
    }

    struct FakeBranches(Seen);
    impl BetaBranchesPort for FakeBranches {
        fn branches<'a>(
            &'a self,
            company: &'a str,
            branch: Option<&'a str>,
        ) -> BetaHttpPortFuture<'a, Vec<Value>> {
            self.0
                .lock()
                .unwrap()
                .push(format!("branches:{company}:{}", branch.unwrap_or("-")));
            Box::pin(async move { Ok(vec![json!({"id": "b1", "display_name": "HQ"})]) })
        }
    }

    struct FakeAudience(Seen);
    impl BetaAudiencePort for FakeAudience {
        fn audience_options<'a>(
            &'a self,
            actor: &'a BetaHttpActor,
        ) -> BetaHttpPortFuture<'a, (Value, Value)> {
            self.0
                .lock()
                .unwrap()
                .push(format!("audience:{}", actor.user_id));
            Box::pin(async move { Ok((json!([{"value": "company"}]), json!([{"id": "pr1"}]))) })
        }
    }

    struct FakePeople(Seen);
    impl BetaStaffPeoplePort for FakePeople {
        fn staff_people<'a>(&'a self, company: &'a str) -> BetaHttpPortFuture<'a, Vec<Value>> {
            self.0.lock().unwrap().push(format!("people:{company}"));
            Box::pin(async move {
                Ok(vec![
                    json!({"user_id": "u2", "legal_name": "Ada", "branch_id": "b1"}),
                ])
            })
        }
    }

    struct FakeDrafts(Seen);
    impl BetaPostDraftsPort for FakeDrafts {
        fn post_drafts<'a>(&'a self, actor: &'a BetaHttpActor) -> BetaHttpPortFuture<'a, Value> {
            self.0
                .lock()
                .unwrap()
                .push(format!("drafts:{}", actor.user_id));
            Box::pin(async move { Ok(json!([{"id": "d1"}])) })
        }
    }

    struct FakeTasks(Seen);
    impl BetaTaskListPort for FakeTasks {
        fn list_tasks<'a>(&'a self, actor: &'a BetaHttpActor) -> BetaHttpPortFuture<'a, Value> {
            self.0
                .lock()
                .unwrap()
                .push(format!("tasks:{}", actor.company_id));
            Box::pin(async move { Ok(json!([{"id": "t1"}])) })
        }
    }

    struct FakeSuggestions(Seen);
    impl BetaSuggestionsPort for FakeSuggestions {
        fn suggestions<'a>(
            &'a self,
            actor: &'a BetaHttpActor,
            trigger: &'a str,
            q: &'a str,
            cookie: Option<&'a str>,
        ) -> BetaHttpPortFuture<'a, Value> {
            self.0.lock().unwrap().push(format!(
                "suggest:{}:{}:{}:{}",
                actor.company_id,
                trigger,
                q,
                cookie.unwrap_or("-")
            ));
            Box::pin(async move { Ok(json!([{"kind": "person", "label": "Ada"}])) })
        }
    }

    struct FakeRetry(Seen);
    impl BetaAgentReplyRetryPort for FakeRetry {
        fn retry_agent_reply<'a>(
            &'a self,
            actor: &'a BetaHttpActor,
            id: &'a str,
            key: &'a str,
        ) -> BetaHttpPortFuture<'a, Value> {
            self.0
                .lock()
                .unwrap()
                .push(format!("retry:{}:{}:{}", actor.user_id, id, key));
            Box::pin(async move { Ok(json!({"id": id})) })
        }
    }

    fn backend(seen: &Seen) -> PgBetaHttpBackend {
        PgBetaHttpBackend {
            branches: Arc::new(FakeBranches(seen.clone())),
            audience: Some(Arc::new(FakeAudience(seen.clone()))),
            people: Some(Arc::new(FakePeople(seen.clone()))),
            drafts: Some(Arc::new(FakeDrafts(seen.clone()))),
            tasks: Some(Arc::new(FakeTasks(seen.clone()))),
            suggestions: Some(Arc::new(FakeSuggestions(seen.clone()))),
            agent_reply: Some(Arc::new(FakeRetry(seen.clone()))),
            home: None,
            base: None,
        }
    }

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            let wire = match *name {
                "company" => "x-erpx-context-company",
                "user" => "x-erpx-context-user",
                "assignment" => "x-erpx-context-assignment",
                "branch" => "x-erpx-workspace-branch",
                "department" => "x-erpx-workspace-department",
                "cookie" => "cookie",
                other => other,
            };
            map.insert(
                wire.parse::<HeaderName>().unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    fn request<'a>(headers: &'a HeaderMap, command: BetaHttpCommand) -> BetaHttpRequest<'a> {
        BetaHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            command,
        }
    }

    #[test]
    fn actor_requires_bounded_company_and_user() {
        let ok = headers(&[("company", "acme:co"), ("user", "user-1")]);
        let actor = beta_http_actor(&ok).unwrap();
        assert_eq!(actor.company_id, "acme:co");
        assert_eq!(actor.assignment_id, None);
        let missing = headers(&[("user", "user-1")]);
        assert_eq!(
            beta_http_actor(&missing).unwrap_err().code,
            "MANAGE_ERPX_BETA_HTTP_REQUEST_INVALID"
        );
        let unbounded = headers(&[("company", "bad company!"), ("user", "user-1")]);
        assert_eq!(
            beta_http_actor(&unbounded).unwrap_err().code,
            "MANAGE_ERPX_BETA_HTTP_REQUEST_INVALID"
        );
        let full = headers(&[
            ("company", "acme:co"),
            ("user", "user-1"),
            ("assignment", "a1"),
            ("branch", "hq"),
            ("department", "ops"),
        ]);
        let actor = beta_http_actor(&full).unwrap();
        assert_eq!(actor.assignment_id.as_deref(), Some("a1"));
        assert_eq!(actor.branch_id.as_deref(), Some("hq"));
        assert_eq!(actor.department_id.as_deref(), Some("ops"));
    }

    #[test]
    fn workspace_base_shapes_mirror_ts() {
        let base = |branch: Option<&str>, department: Option<&str>| {
            workspace_base(
                "acme",
                &BetaHttpActor {
                    company_id: "c1".into(),
                    user_id: "u1".into(),
                    assignment_id: None,
                    branch_id: branch.map(str::to_owned),
                    department_id: department.map(str::to_owned),
                },
            )
        };
        assert_eq!(base(None, None), "/holdings/acme");
        assert_eq!(base(Some("hq"), None), "/holdings/acme/branches/hq");
        assert_eq!(
            base(Some("hq"), Some("ops")),
            "/holdings/acme/branches/hq/departments/ops"
        );
        assert_eq!(base(None, Some("ops")), "/holdings/acme/departments/ops");
    }

    #[test]
    fn meta_facts_shape_matches_assemble_meta_input() {
        let actor = BetaHttpActor {
            company_id: "c1".into(),
            user_id: "u1".into(),
            assignment_id: Some("a1".into()),
            branch_id: None,
            department_id: None,
        };
        let facts = meta_facts(
            &actor,
            "/holdings/acme",
            vec![json!({"id": "b1"})],
            json!([]),
            json!([]),
            vec![json!({"user_id": "u2"})],
            json!([]),
            json!([]),
        );
        assert_eq!(facts["companyId"], "c1");
        assert_eq!(facts["assignmentId"], "a1");
        assert_eq!(facts["base"], "/holdings/acme");
        assert_eq!(facts["branches"][0]["id"], "b1");
    }

    fn execute<'a>(
        backend: &'a PgBetaHttpBackend,
        headers: &'a HeaderMap,
        command: BetaHttpCommand,
    ) -> BetaHttpFuture<'a, BetaHttpResponse> {
        backend.execute(request(headers, command))
    }

    #[tokio::test]
    async fn meta_executes_in_ts_order_with_fake_ports() {
        let seen = seen();
        let backend = backend(&seen);
        let headers = headers(&[
            ("company", "acme:co"),
            ("user", "user-1"),
            ("assignment", "a1"),
            ("branch", "b1"),
        ]);
        let reply = execute(&backend, &headers, BetaHttpCommand::Meta)
            .await
            .unwrap();
        assert_eq!(reply.data["companyId"], "acme:co");
        assert_eq!(reply.data["userId"], "user-1");
        assert_eq!(reply.data["assignmentId"], "a1");
        assert_eq!(reply.data["base"], "/holdings/acme/branches/b1");
        assert_eq!(reply.data["branches"][0]["display_name"], "HQ");
        assert_eq!(reply.data["audiences"][0]["value"], "company");
        assert_eq!(reply.data["projects"][0]["id"], "pr1");
        assert_eq!(reply.data["people"][0]["legal_name"], "Ada");
        assert_eq!(reply.data["drafts"][0]["id"], "d1");
        assert_eq!(reply.data["tasks"][0]["id"], "t1");
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "branches:acme:co:b1".to_owned(),
                "audience:user-1".to_owned(),
                "people:acme:co".to_owned(),
                "drafts:user-1".to_owned(),
                "tasks:acme:co".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn meta_fails_closed_in_ts_order() {
        let seen = seen();
        let mut backend = backend(&seen);
        backend.audience = None;
        let headers = headers(&[("company", "acme:co"), ("user", "user-1")]);
        let error = execute(&backend, &headers, BetaHttpCommand::Meta)
            .await
            .unwrap_err();
        assert_eq!(error.code, "BETA_META_AUDIENCE_PORT_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        // Branches ran first, nothing after the missing port.
        assert_eq!(*seen.lock().unwrap(), vec!["branches:acme:co:-".to_owned()]);
        backend.audience = Some(Arc::new(FakeAudience(seen.clone())));
        backend.people = None;
        let error = execute(&backend, &headers, BetaHttpCommand::Meta)
            .await
            .unwrap_err();
        assert_eq!(error.code, "BETA_META_PEOPLE_PORT_UNAVAILABLE");
        backend.people = Some(Arc::new(FakePeople(seen.clone())));
        backend.drafts = None;
        let error = execute(&backend, &headers, BetaHttpCommand::Meta)
            .await
            .unwrap_err();
        assert_eq!(error.code, "BETA_META_DRAFTS_PORT_UNAVAILABLE");
        backend.drafts = Some(Arc::new(FakeDrafts(seen.clone())));
        backend.tasks = None;
        let error = execute(&backend, &headers, BetaHttpCommand::Meta)
            .await
            .unwrap_err();
        assert_eq!(error.code, "BETA_META_TASKS_PORT_UNAVAILABLE");
    }

    #[tokio::test]
    async fn workspace_base_pin_overrides_derived_base() {
        let seen = seen();
        let headers = headers(&[
            ("company", "acme:co"),
            ("user", "user-1"),
            ("branch", "b1"),
        ]);
        let pinned = backend(&seen).with_workspace_base("/pinned".into());
        let reply = execute(&pinned, &headers, BetaHttpCommand::Meta)
            .await
            .unwrap();
        assert_eq!(reply.data["base"], "/pinned");
        // Values without a leading slash or over 200 chars are ignored.
        let unpinned = backend(&seen).with_workspace_base("relative".into());
        let reply = execute(&unpinned, &headers, BetaHttpCommand::Meta)
            .await
            .unwrap();
        assert_eq!(reply.data["base"], "/holdings/acme/branches/b1");
        let long = backend(&seen).with_workspace_base(format!("/{}", "x".repeat(200)));
        let reply = execute(&long, &headers, BetaHttpCommand::Meta)
            .await
            .unwrap();
        assert_eq!(reply.data["base"], "/holdings/acme/branches/b1");
    }

    #[test]
    fn actor_rejects_duplicate_context_headers() {
        let mut map = headers(&[("company", "acme:co"), ("user", "user-1")]);
        map.append(
            "x-erpx-context-company".parse::<HeaderName>().unwrap(),
            HeaderValue::from_str("acme:co").unwrap(),
        );
        assert_eq!(
            beta_http_actor(&map).unwrap_err().code,
            "MANAGE_ERPX_BETA_HTTP_REQUEST_INVALID"
        );
    }

    #[tokio::test]
    async fn suggestions_retry_home_fail_closed_without_ports() {
        let seen = seen();
        let mut backend = backend(&seen);
        backend.suggestions = None;
        backend.agent_reply = None;
        let headers = headers(&[
            ("company", "acme:co"),
            ("user", "user-1"),
            ("cookie", "session=1"),
        ]);
        let error = execute(
            &backend,
            &headers,
            BetaHttpCommand::Suggestions {
                trigger: "@".into(),
                q: "ad".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "BETA_SUGGESTIONS_PORT_UNAVAILABLE");
        let error = execute(
            &backend,
            &headers,
            BetaHttpCommand::AgentReplyRetry {
                id: "r1".into(),
                key: "valid-key-1".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "BETA_AGENT_REPLY_PORT_UNAVAILABLE");
        let error = execute(
            &backend,
            &headers,
            BetaHttpCommand::HomeFeed {
                filter: BetaHomeFilter::default(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "BETA_HOME_PORT_UNAVAILABLE");
        // Bound ports receive the actor and the forwarded cookie.
        backend.suggestions = Some(Arc::new(FakeSuggestions(seen.clone())));
        let reply = execute(
            &backend,
            &headers,
            BetaHttpCommand::Suggestions {
                trigger: "#".into(),
                q: "ta".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(reply.data[0]["label"], "Ada");
        assert_eq!(
            seen.lock().unwrap().last().unwrap(),
            "suggest:acme:co:#:ta:session=1"
        );
        // Repeated Cookie headers combine like TS `headers.get('cookie')`.
        let mut two_cookies = headers.clone();
        two_cookies.append(
            "cookie".parse::<HeaderName>().unwrap(),
            HeaderValue::from_str("theme=dark").unwrap(),
        );
        execute(
            &backend,
            &two_cookies,
            BetaHttpCommand::Suggestions {
                trigger: "@".into(),
                q: "ad".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            seen.lock().unwrap().last().unwrap(),
            "suggest:acme:co:@:ad:session=1, theme=dark"
        );
    }

    fn lazy_pool() -> DatabasePool {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config = DatabaseConfig::from_url("postgres://unused.invalid/erpx").unwrap();
        connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: std::time::Duration::from_secs(1),
            },
        )
        .unwrap()
    }

    #[tokio::test]
    async fn with_owner_ports_binds_the_suggestions_owner() {
        let backend = PgBetaHttpBackend::with_owner_ports(lazy_pool());
        assert!(backend.suggestions.is_some());
        assert!(backend.audience.is_some());
        assert!(backend.agent_reply.is_some());
        let plain = PgBetaHttpBackend::new(lazy_pool());
        assert!(plain.suggestions.is_none());
    }

    async fn start_router(backend: PgBetaHttpBackend) -> std::net::SocketAddr {
        let router = super::super::beta_http::beta_http_router(vec![
            super::super::beta_http::BetaHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(backend),
            },
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    const CTX: &str = "x-erpx-context-company: acme:co\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: a1\r\n";

    #[tokio::test]
    async fn router_meta_suggestions_retry_with_production_backend() {
        let seen = seen();
        let addr = start_router(backend(&seen)).await;
        let (status, body) = http(
            addr,
            &format!(
                "GET /api/v1/holdings/acme/beta/meta HTTP/1.1\r\nHost: acme.example.test\r\n{CTX}Connection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["handoffContext"]["companyId"], "acme:co");
        assert_eq!(body["data"]["handoffContext"]["assignmentId"], "a1");
        assert_eq!(body["data"]["handoffContext"]["base"], "/holdings/acme");
        assert_eq!(body["data"]["people"][0]["name"], "Ada");
        assert_eq!(body["data"]["people"][0]["branchId"], "b1");
        assert_eq!(body["data"]["branches"][0]["display_name"], "HQ");
        assert_eq!(body["data"]["tasks"][0]["id"], "t1");
        let (status, body) = http(
            addr,
            &format!(
                "GET /api/v1/holdings/acme/beta/suggestions?trigger=%40&q=ad HTTP/1.1\r\nHost: acme.example.test\r\n{CTX}Connection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"][0]["label"], "Ada");
        let (status, body) = http(
            addr,
            &format!(
                "POST /api/v1/holdings/acme/beta/agent-replies/reply-1 HTTP/1.1\r\nHost: acme.example.test\r\n{CTX}Content-Type: application/json\r\nIdempotency-Key: valid-key-1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"], json!({"id": "reply-1"}));
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "branches:acme:co:-".to_owned(),
                "audience:user-1".to_owned(),
                "people:acme:co".to_owned(),
                "drafts:user-1".to_owned(),
                "tasks:acme:co".to_owned(),
                "suggest:acme:co:@:ad:-".to_owned(),
                "retry:user-1:reply-1:valid-key-1".to_owned(),
            ]
        );
        // Missing context headers fail closed before any port runs.
        let (status, body) = http(
            addr,
            "GET /api/v1/holdings/acme/beta/meta HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body["error"]["code"],
            "MANAGE_ERPX_BETA_HTTP_REQUEST_INVALID"
        );
    }
}
