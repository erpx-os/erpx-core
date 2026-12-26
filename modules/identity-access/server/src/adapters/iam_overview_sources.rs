//! Composition-ready source ports for the two transports the IAM
//! console Postgres adapter deliberately does not own: the native
//! lane-45 session-list read (`ownSessions`) and the lane-11
//! directory/role shaping inputs.
//!
//! `PgIamConsole::sessions` fails closed with
//! `NATIVE_SESSION_LIST_REQUIRED` because the Control `session`
//! table is read by the mounted lane-45 owner, not by holding SQL.
//! [`ConsoleReadsWithSessions`] closes that gap in-crate: it
//! delegates every read/command port to the wrapped console adapter
//! and serves `sessions` from an injected [`ConsoleSessionSource`]
//! (production: [`PgConsoleSessionSource`], a lane-45
//! `PgSessionListRead` over the composition Control pool).
//!
//! [`Lane11ConsoleShaping`] pins the lane-11 shaping inputs
//! (Company boundary, fixed directory kind, `can_manage` projection
//! flag, bounded role ids) before they reach the pool-backed
//! `PersonIdentityQuery`, so composition feeds the console the same
//! validated shapes the lane-11 HTTP owner serves. No SQL lives
//! here; no fallback is offered when a source is absent.
use super::native_lane_11::application::{
    PersonIdentityFuture, PersonIdentityQuery, load_directory_config, load_role, load_role_ids,
    load_roles,
};
use super::native_lane_11::domain::{
    DirectoryConfigResponse, RoleIdsResponse, RoleResponse, RolesResponse,
};
use super::native_lane_45::application::{SessionListRead, execute as execute_session_list};
use super::native_lane_45::postgres::PgSessionListRead;
use super::iam_console_postgres::overview_value;
use crate::application::iam_console::{
    IamConsoleCommandPorts, IamConsoleFuture, IamConsoleReadPorts, IamInspectorPorts,
};
use crate::domain::iam_console::{AuditCursor, IamConsoleActor};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

/// Session-list source for the overview `ownSessions` field.
/// Returns the pinned lane-45 row array as JSON
/// (`[{id,createdAt,expiresAt,userAgent}]`).
pub trait ConsoleSessionSource: Send {
    fn sessions<'a>(&'a mut self, user_id: &'a str) -> IamConsoleFuture<'a, Value>;
}

/// Adapts any lane-45 [`SessionListRead`] to [`ConsoleSessionSource`]
/// through the lane-45 `execute` boundary (actor validation lives
/// there, exactly as for the mounted HTTP read).
pub struct Lane45SessionSource<R> {
    reader: R,
}

impl<R: SessionListRead> Lane45SessionSource<R> {
    pub fn new(reader: R) -> Self {
        Self { reader }
    }
}

impl<R: SessionListRead> ConsoleSessionSource for Lane45SessionSource<R> {
    fn sessions<'a>(&'a mut self, user_id: &'a str) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move {
            let rows = execute_session_list(&self.reader, user_id).await?;
            Ok(serde_json::to_value(rows).unwrap_or(Value::Null))
        })
    }
}

/// Production session source: lane-45 owner reader over the
/// composition-held Control pool.
pub type PgConsoleSessionSource = Lane45SessionSource<PgSessionListRead>;

impl PgConsoleSessionSource {
    pub fn pg(control: DatabasePool) -> Self {
        Self::new(PgSessionListRead::new(control))
    }
}

/// Delegating console ports: every method forwards to `inner`
/// except `sessions`, which is served by the injected source.
pub struct ConsoleReadsWithSessions<P, S> {
    inner: P,
    source: S,
}

impl<P, S> ConsoleReadsWithSessions<P, S> {
    pub fn new(inner: P, source: S) -> Self {
        Self { inner, source }
    }
    pub fn into_parts(self) -> (P, S) {
        (self.inner, self.source)
    }
}

impl<P: IamConsoleReadPorts + Send, S: ConsoleSessionSource> IamConsoleReadPorts
    for ConsoleReadsWithSessions<P, S>
{
    fn ready_control<'a>(&'a mut self) -> IamConsoleFuture<'a, ()> {
        self.inner.ready_control()
    }
    fn role_ids<'a>(&'a mut self, company_id: &'a str) -> IamConsoleFuture<'a, Vec<String>> {
        self.inner.role_ids(company_id)
    }
    fn role<'a>(
        &'a mut self,
        company_id: &'a str,
        id: &'a str,
    ) -> IamConsoleFuture<'a, Option<Value>> {
        self.inner.role(company_id, id)
    }
    fn audit_page<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        needle: &'a str,
        after: Option<&'a AuditCursor>,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.audit_page(actor, needle, after)
    }
    fn assignments<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        self_scope: bool,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.assignments(actor, self_scope)
    }
    fn people<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.people(actor)
    }
    fn nodes<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.nodes(actor)
    }
    fn migrations<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.migrations(actor)
    }
    fn users<'a>(&'a mut self, ids: &'a [String]) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.users(ids)
    }
    fn mfa_status<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, Option<bool>> {
        self.inner.mfa_status(actor)
    }
    fn campaigns<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.campaigns(actor)
    }
    fn campaign_items<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        campaigns: &'a [Value],
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.campaign_items(actor, campaigns)
    }
    fn sessions<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Value> {
        let user_id = actor.user_id.clone();
        Box::pin(async move { self.source.sessions(&user_id).await })
    }
    fn connections<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        can_manage_directory: bool,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.connections(actor, can_manage_directory)
    }
    fn groups<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.groups(actor)
    }
    fn previews<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.previews(actor)
    }
    fn mappings<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.mappings(actor)
    }
    fn identities<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.identities(actor)
    }
    fn reviews<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.reviews(actor)
    }
    fn recent_audit<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        self.inner.recent_audit(actor)
    }
    fn assignment_active<'a>(
        &'a mut self,
        row_id: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, Option<bool>> {
        self.inner.assignment_active(row_id, now)
    }
}

impl<P: IamConsoleCommandPorts, S> IamConsoleCommandPorts for ConsoleReadsWithSessions<P, S> {
    fn user_exists<'a>(&'a mut self, user_id: &'a str) -> IamConsoleFuture<'a, bool> {
        self.inner.user_exists(user_id)
    }
    fn validate_grant<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        grant: &'a Value,
        parent_id: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, Value> {
        self.inner.validate_grant(actor, grant, parent_id, now)
    }
    fn insert_review<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        kind: &'a str,
        payload: &'a Value,
        reason: &'a str,
        now: i64,
        new_id: &'a str,
    ) -> IamConsoleFuture<'a, Value> {
        self.inner
            .insert_review(actor, kind, payload, reason, now, new_id)
    }
    fn known_group<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        connection_id: &'a str,
        group_id: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        self.inner.known_group(actor, connection_id, group_id)
    }
    fn preview_group_ids<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        connection_id: &'a str,
    ) -> IamConsoleFuture<'a, Vec<String>> {
        self.inner.preview_group_ids(actor, connection_id)
    }
    fn fresh_connection<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        connection_id: &'a str,
        observed_now: i64,
    ) -> IamConsoleFuture<'a, bool> {
        self.inner
            .fresh_connection(actor, connection_id, observed_now)
    }
    fn linked_person<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        person_id: &'a str,
        local_user_id: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        self.inner.linked_person(actor, person_id, local_user_id)
    }
    fn unlinked_identity<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        identity_id: &'a str,
        connection_id: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        self.inner
            .unlinked_identity(actor, identity_id, connection_id)
    }
    fn same_person<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        user_id: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        self.inner.same_person(actor, user_id)
    }
    fn protected_identity<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        user_id: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        self.inner.protected_identity(actor, user_id)
    }
    fn platform_identity<'a>(&'a mut self, user_id: &'a str) -> IamConsoleFuture<'a, bool> {
        self.inner.platform_identity(user_id)
    }
    fn insert_migration_batch<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        id: &'a str,
        connection_id: &'a str,
        users_json: &'a Value,
        now: i64,
    ) -> IamConsoleFuture<'a, ()> {
        self.inner
            .insert_migration_batch(actor, id, connection_id, users_json, now)
    }
    fn recovery_owner<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        user_id: &'a str,
        owner: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, bool> {
        self.inner.recovery_owner(actor, user_id, owner, now)
    }
    fn recovery_identity<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        user_id: &'a str,
    ) -> IamConsoleFuture<'a, Option<Value>> {
        self.inner.recovery_identity(actor, user_id)
    }
    fn local_recovery_ready<'a>(&'a mut self, user_id: &'a str) -> IamConsoleFuture<'a, bool> {
        self.inner.local_recovery_ready(user_id)
    }
}

impl<P: IamConsoleReadPorts + IamInspectorPorts + Send, S: ConsoleSessionSource> IamInspectorPorts
    for ConsoleReadsWithSessions<P, S>
{
    fn overview<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move { overview_value(self, actor).await })
    }
    fn person<'a>(
        &'a mut self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> IamConsoleFuture<'a, Option<String>> {
        self.inner.person(company_id, user_id)
    }
    fn aliases<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> IamConsoleFuture<'a, Vec<String>> {
        self.inner.aliases(company_id, person_id)
    }
    fn access<'a>(
        &'a mut self,
        target: &'a Value,
        kind: &'a str,
        id: &'a str,
    ) -> IamConsoleFuture<'a, Value> {
        self.inner.access(target, kind, id)
    }
    fn record<'a>(
        &'a mut self,
        company_id: &'a str,
        kind: &'a str,
        id: &'a str,
    ) -> IamConsoleFuture<'a, Value> {
        self.inner.record(company_id, kind, id)
    }
    fn flow<'a>(
        &'a mut self,
        target: &'a Value,
        kind: &'a str,
        id: &'a str,
    ) -> IamConsoleFuture<'a, (bool, Option<String>)> {
        self.inner.flow(target, kind, id)
    }
    fn is_api_error(error: &BusinessError) -> bool {
        P::is_api_error(error)
    }
}

/// Lane-11 shaping inputs for the console directory/role reads.
/// Each call runs the lane-11 `load_*` boundary (Company check,
/// fixed kind, `can_manage` flag, bounded ids, projection pin)
/// against the injected owner query; composition passes the
/// resulting rows to the console overview unchanged.
pub struct Lane11ConsoleShaping<Q> {
    query: Q,
}

impl<Q: PersonIdentityQuery> Lane11ConsoleShaping<Q> {
    pub fn new(query: Q) -> Self {
        Self { query }
    }
    pub fn query(&self) -> &Q {
        &self.query
    }
    pub async fn connections(
        &self,
        company: &str,
        actor: &str,
    ) -> Result<DirectoryConfigResponse, BusinessError> {
        load_directory_config(&self.query, company, actor, "connections").await
    }
    pub async fn groups(
        &self,
        company: &str,
        actor: &str,
    ) -> Result<DirectoryConfigResponse, BusinessError> {
        load_directory_config(&self.query, company, actor, "groups").await
    }
    pub async fn previews(
        &self,
        company: &str,
        actor: &str,
    ) -> Result<DirectoryConfigResponse, BusinessError> {
        load_directory_config(&self.query, company, actor, "previews").await
    }
    pub async fn identities(
        &self,
        company: &str,
        actor: &str,
    ) -> Result<DirectoryConfigResponse, BusinessError> {
        load_directory_config(&self.query, company, actor, "identities").await
    }
    pub async fn directory(
        &self,
        company: &str,
        actor: &str,
        kind: &str,
    ) -> Result<DirectoryConfigResponse, BusinessError> {
        load_directory_config(&self.query, company, actor, kind).await
    }
    pub async fn role(
        &self,
        company: &str,
        actor: &str,
        id: &str,
    ) -> Result<RoleResponse, BusinessError> {
        load_role(&self.query, company, actor, id).await
    }
    pub async fn roles(
        &self,
        company: &str,
        actor: &str,
        ids: &[String],
    ) -> Result<RolesResponse, BusinessError> {
        load_roles(&self.query, company, actor, ids).await
    }
    pub async fn role_ids(
        &self,
        company: &str,
        actor: &str,
    ) -> Result<RoleIdsResponse, BusinessError> {
        load_role_ids(&self.query, company, actor).await
    }
}

/// Keeps the lane-11 future alias reachable for composition probes
/// implementing [`PersonIdentityQuery`] beside this port.
#[allow(dead_code)]
type _Lane11Future<'a, T> = PersonIdentityFuture<'a, T>;
