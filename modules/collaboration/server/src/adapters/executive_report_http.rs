//! Native HTTP ingress for the executive report READ routes
//! `GET /api/v1/holdings/{slug}/executive…`, mirroring the retained
//! TS route and `application/executive/reports.ts` read functions:
//!
//! | GET subpath | Retained behavior |
//! |---|---|
//! | (none) | `reportLibrary` |
//! | `/{id}` | `reportView` |
//! | `/{id}/data` | `reportData` (query filters only when `from` present) |
//! | `/{id}/context` | `requireAuthor`, then `canEdit` gate, then `executiveAiContext` |
//! | `/{id}/jobs` | owned by the generation router; no route here |
//! | `/{id}/recipients?q=` | `recipients` (query sliced to 100 chars) |
//! | `/{id}/preview-contexts?recipientId=` | `recipientPreviewContexts` |
//! | `/{id}/transfer-candidates` | `ownershipCandidates` |
//! | anything else | no route here (axum 404); TS keeps serving via gateway |
//!
//! Registration follows the `daily_plan_http` / `calendar_http` style: exact
//! registered Holding host/slug targets, `{data}` envelope with
//! `private, no-store`, service logic behind
//! [`ExecutiveReportRepository`] (owner reads) and
//! [`ExecutiveReportPorts`] (composition-owned actor, authority, metric and
//! IAM facts). This router never mints an actor.
//!
//! Left on TS exactly (no route registered here): every POST write
//! (`create`, `save`, `restore`, `share`, `preview`, `transfer`, `revoke`,
//! `generate`, `cancel`), the SSE stream `GET /{id}/events`, the evidence
//! search/read branches `GET /evidence` and `GET /evidence/{metric}/{recordId}`
//! (cross-owner evidence sources; only the collaboration-owned slice is
//! native, in `notification_statement`), `POST /ezze-demo`, and all
//! `/api/mcp/executive` tool execution.
use crate::adapters::http_ingress::{bounded, error_response, valid_origin};
use crate::domain::daily_plan::canonicalize_links;
use crate::domain::executive_report::{
    AccessSetupRow, Definition, Filters, GenerationJobRow, LibraryRow, OwnershipCandidateRow,
    PreviewAssignmentRow, RecipientRow, ReportRow, RevisionRow, ShareRefRow, ShareRow, Widget,
    executive_scope, metric_key, missing, parse_definition, parse_filters_query,
    parse_filters_value, parse_proposal, previous_period, scope_label, share_view, store_invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State, header, routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type ExecutiveReportFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Gateway actor facts. `permissions` is the resolved effective set; when it
/// is empty the nested `iam.permissions` of a stored publisher snapshot is
/// used (distribution reads re-derive the publisher actor from
/// `publisher_json`, TS `JSON.parse(share.publisher_json)`).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExecutiveActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub holding_id: String,
    pub holding_slug: String,
    #[allow(dead_code)]
    pub holding_name: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub iam: Option<IamSnapshot>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IamSnapshot {
    pub permissions: Vec<String>,
    pub role_revision: Option<i64>,
    pub identity_version: Option<i64>,
}

impl ExecutiveActor {
    pub fn effective_permissions(&self) -> &[String] {
        if !self.permissions.is_empty() {
            return &self.permissions;
        }
        match &self.iam {
            Some(iam) => &iam.permissions,
            None => &[],
        }
    }

    pub fn role_revision(&self) -> Option<i64> {
        self.iam.as_ref().and_then(|iam| iam.role_revision)
    }

    pub fn identity_version(&self) -> Option<i64> {
        self.iam.as_ref().and_then(|iam| iam.identity_version)
    }

    pub fn scope_key(&self) -> String {
        executive_scope(
            &self.company_id,
            &self.assignment_id,
            self.branch_id.as_deref(),
            self.department_id.as_deref(),
            self.role_revision(),
            self.identity_version(),
        )
    }
}

/// TS `iamRoles` result entry.
#[derive(Clone, Debug)]
pub struct IamRoleInfo {
    pub name: String,
    pub scopes: Vec<String>,
    #[allow(dead_code)]
    pub permissions: Vec<String>,
}

/// Owner-read repository port (TS `ExecutiveReportRepository` read methods
/// plus the generation-history source). The Postgres implementation is
/// [`crate::adapters::executive_report_pg::PgExecutiveReportRepository`].
pub trait ExecutiveReportRepository: Send + Sync {
    fn report_access_row<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
    ) -> ExecutiveReportFuture<'a, Option<ReportRow>>;
    fn report_access_share<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> ExecutiveReportFuture<'a, Option<ShareRow>>;
    fn shared_report_effect<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> ExecutiveReportFuture<'a, bool>;
    fn view_shares<'a>(&'a self, id: &'a str) -> ExecutiveReportFuture<'a, Vec<ShareRow>>;
    fn view_revisions<'a>(&'a self, id: &'a str) -> ExecutiveReportFuture<'a, Vec<RevisionRow>>;
    fn library_rows<'a>(
        &'a self,
        user_id: &'a str,
        now: i64,
        company_id: &'a str,
        user_id2: &'a str,
        author: i64,
    ) -> ExecutiveReportFuture<'a, Vec<LibraryRow>>;
    fn library_access_setup<'a>(
        &'a self,
        now: i64,
        now2: i64,
        now3: i64,
        company_id: &'a str,
    ) -> ExecutiveReportFuture<'a, Vec<AccessSetupRow>>;
    #[allow(clippy::too_many_arguments)]
    fn recipients<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
        q: &'a str,
        now: i64,
        now2: i64,
        now3: i64,
        now4: i64,
    ) -> ExecutiveReportFuture<'a, Vec<RecipientRow>>;
    fn preview_assignment_effect<'a>(
        &'a self,
        company_id: &'a str,
        recipient_id: &'a str,
        now: i64,
    ) -> ExecutiveReportFuture<'a, bool>;
    fn preview_assignment_rows<'a>(
        &'a self,
        company_id: &'a str,
        recipient_id: &'a str,
        now: i64,
        now2: i64,
        now3: i64,
        now4: i64,
    ) -> ExecutiveReportFuture<'a, Vec<PreviewAssignmentRow>>;
    fn preview_current_rows<'a>(
        &'a self,
        company_id: &'a str,
        recipient_id: &'a str,
        now: i64,
    ) -> ExecutiveReportFuture<'a, Vec<String>>;
    fn ownership_rows<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
        now: i64,
        now2: i64,
        now3: i64,
        now4: i64,
    ) -> ExecutiveReportFuture<'a, Vec<OwnershipCandidateRow>>;
    fn ownership_active_contexts<'a>(
        &'a self,
        company_id: &'a str,
        now: i64,
        ids: Vec<String>,
    ) -> ExecutiveReportFuture<'a, Vec<String>>;
    fn ownership_shares<'a>(&'a self, id: &'a str) -> ExecutiveReportFuture<'a, Vec<ShareRefRow>>;
    fn generation_history<'a>(
        &'a self,
        report_id: &'a str,
        user_id: &'a str,
        assignment_id: &'a str,
        scope_key: &'a str,
    ) -> ExecutiveReportFuture<'a, Vec<GenerationJobRow>>;
}

/// Composition-owned facts (TS `ExecutiveReportPorts` read-side subset):
/// session/actor resolution, authority and author checks, permission
/// registry, metric catalog/query/widget rendering, IAM roles, coverage and
/// the AI-context assembly. Cross-owner metric SQL stays with its owners.
pub trait ExecutiveReportPorts: Send + Sync {
    fn resolve_actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> ExecutiveReportFuture<'a, ExecutiveActor>;
    fn current_authority<'a>(&'a self, actor: &'a ExecutiveActor) -> ExecutiveReportFuture<'a, ()>;
    fn can_author<'a>(&'a self, actor: &'a ExecutiveActor) -> ExecutiveReportFuture<'a, bool>;
    fn require_author<'a>(
        &'a self,
        actor: &'a ExecutiveActor,
        permission: &'a str,
    ) -> ExecutiveReportFuture<'a, ()>;
    fn executive_eligible<'a>(
        &'a self,
        actor: &'a ExecutiveActor,
    ) -> ExecutiveReportFuture<'a, bool>;
    fn has_permission(&self, actor: &ExecutiveActor, permission: &str) -> bool;
    fn metric_catalog<'a>(
        &'a self,
        actor: &'a ExecutiveActor,
    ) -> ExecutiveReportFuture<'a, Vec<Value>>;
    fn query_metric<'a>(
        &'a self,
        actor: &'a ExecutiveActor,
        metric: &'a str,
        filters: &'a Filters,
        breakdown: Option<&'a str>,
    ) -> ExecutiveReportFuture<'a, Value>;
    fn metric_supports_comparison(&self, metric: &str) -> bool;
    fn metric_unavailable(
        &self,
        metric: &str,
        reason: &str,
        status: &str,
        currency: &str,
        now: i64,
    ) -> Value;
    fn html_widget_document(&self, widget: &Value, data: &Value, accent: &str) -> Value;
    fn iam_roles<'a>(
        &'a self,
        company_id: &'a str,
        roles: &'a [String],
    ) -> ExecutiveReportFuture<'a, BTreeMap<String, IamRoleInfo>>;
    fn executive_coverage(&self) -> Value;
    fn executive_ai_context<'a>(
        &'a self,
        actor: &'a ExecutiveActor,
        filters: &'a Filters,
    ) -> ExecutiveReportFuture<'a, Value>;
}

/// Outcome of the TS `reportAccess` gate shared by every read.
pub struct ReportAccess {
    pub report: ReportRow,
    pub share: Option<ShareRow>,
    pub owner: bool,
    pub definition: Definition,
    pub filters: Filters,
    pub can_edit: bool,
}

fn parse_stored<T>(
    text: &str,
    parse: impl Fn(&Value) -> Result<T, BusinessError>,
) -> Result<T, BusinessError> {
    let value: Value = serde_json::from_str(text).map_err(|_| store_invalid())?;
    parse(&value)
}

/// Read application service: a line-port of the TS read functions in
/// `createExecutiveReportApplication` (plus `generationHistory`).
pub struct ExecutiveReportService<R: ExecutiveReportRepository> {
    repository: R,
    ports: Arc<dyn ExecutiveReportPorts>,
    now_ms: fn() -> i64,
}

impl<R: ExecutiveReportRepository> ExecutiveReportService<R> {
    pub fn new(repository: R, ports: Arc<dyn ExecutiveReportPorts>) -> Self {
        Self {
            repository,
            ports,
            now_ms: system_now_ms,
        }
    }

    pub fn with_clock(
        repository: R,
        ports: Arc<dyn ExecutiveReportPorts>,
        now_ms: fn() -> i64,
    ) -> Self {
        Self {
            repository,
            ports,
            now_ms,
        }
    }

    fn now(&self) -> i64 {
        (self.now_ms)()
    }

    pub async fn report_access(
        &self,
        actor: &ExecutiveActor,
        id: &str,
    ) -> Result<ReportAccess, BusinessError> {
        self.ports.current_authority(actor).await?;
        let report = self
            .repository
            .report_access_row(id, &actor.company_id)
            .await?
            .ok_or_else(missing)?;
        let owner = report.owner_id == actor.user_id;
        let share = if owner {
            None
        } else {
            self.repository
                .report_access_share(id, &actor.company_id, &actor.user_id, self.now())
                .await?
        };
        if owner {
            self.ports
                .require_author(actor, "executive.report.create")
                .await?;
        } else if share.is_none() {
            return Err(missing());
        }
        if share.is_some()
            && !self
                .repository
                .shared_report_effect(&actor.company_id, &actor.user_id)
                .await?
        {
            return Err(missing());
        }
        let (definition_text, filters_text) = match &share {
            Some(s) => (s.definition_json.as_str(), s.filters_json.as_str()),
            None => (
                report.definition_json.as_str(),
                report.filters_json.as_str(),
            ),
        };
        let definition = parse_stored(definition_text, parse_definition)?;
        let filters = parse_stored(filters_text, parse_filters_value)?;
        let can_edit = if owner {
            self.ports.has_permission(actor, "executive.report.edit")
        } else {
            share.as_ref().is_some_and(|s| s.role == "editor")
                && self.ports.can_author(actor).await?
                && self.ports.has_permission(actor, "executive.report.edit")
        };
        Ok(ReportAccess {
            report,
            share,
            owner,
            definition,
            filters,
            can_edit,
        })
    }

    pub async fn report_view(
        &self,
        actor: &ExecutiveActor,
        id: &str,
    ) -> Result<Value, BusinessError> {
        let access = self.report_access(actor, id).await?;
        let shares = if access.owner {
            let mut views = Vec::new();
            for share in self.repository.view_shares(id).await? {
                views.push(share_view(&share)?);
            }
            views
        } else {
            Vec::new()
        };
        let revisions = if access.owner {
            self.repository
                .view_revisions(id)
                .await?
                .into_iter()
                .map(|r| json!({"version": r.version, "createdAt": r.created_at}))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        self.ports.current_authority(actor).await?;
        Ok(json!({
            "id": id,
            "definitionVersion": 1,
            "owner": access.owner,
            "canEdit": access.can_edit,
            "canShare": access.owner && self.ports.has_permission(actor, "executive.report.share"),
            "version": access.report.version,
            "definition": serde_json::to_value(&access.definition).map_err(|_| store_invalid())?,
            "filters": serde_json::to_value(&access.filters).map_err(|_| store_invalid())?,
            "lockedFilters": access.share.is_some(),
            "updatedAt": access.report.updated_at,
            "shares": shares,
            "revisions": revisions,
        }))
    }

    pub async fn report_library(&self, actor: &ExecutiveActor) -> Result<Value, BusinessError> {
        self.ports.current_authority(actor).await?;
        let author = self.ports.can_author(actor).await?;
        let rows = self
            .repository
            .library_rows(
                &actor.user_id,
                self.now(),
                &actor.company_id,
                &actor.user_id,
                if author { 1 } else { 0 },
            )
            .await?;
        let mut reports = Vec::with_capacity(rows.len());
        for row in rows {
            let owned = row.report.owner_id == actor.user_id;
            let text = if owned {
                row.report.definition_json.as_str()
            } else {
                row.shared_definition.as_deref().ok_or_else(store_invalid)?
            };
            let definition = parse_stored(text, parse_definition)?;
            reports.push(json!({
                "id": row.report.id,
                "title": definition.title,
                "description": definition.description,
                "theme": definition.theme,
                "version": row.report.version,
                "updatedAt": row.report.updated_at,
                "owner": owned,
                "shared": row.shared_definition.is_some(),
                "widgets": definition.widgets.len(),
            }));
        }
        let access_setup = if self.ports.has_permission(actor, "iam.manage")
            && self.ports.has_permission(actor, "people.read")
            && actor.branch_id.is_none()
            && actor.department_id.is_none()
        {
            let now = self.now();
            self.repository
                .library_access_setup(now, now, now, &actor.company_id)
                .await?
                .into_iter()
                .map(|r| json!({"id": r.id, "name": r.name, "level": r.level, "ready": r.ready}))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        Ok(json!({
            "canCreate": author,
            "reports": reports,
            "catalog": self.ports.metric_catalog(actor).await?,
            "coverage": self.ports.executive_coverage(),
            "eligible": self.ports.executive_eligible(actor).await?,
            "accessSetup": access_setup,
        }))
    }

    pub async fn report_data(
        &self,
        actor: &ExecutiveActor,
        id: &str,
        filters: Option<Filters>,
    ) -> Result<Value, BusinessError> {
        let access = self.report_access(actor, id).await?;
        let mut effective = if access.share.is_some() {
            access.filters.clone()
        } else {
            filters.clone().unwrap_or_else(|| access.filters.clone())
        };
        if access.share.is_some()
            && let Some(requested) = &filters
            && requested.currency == access.filters.currency
            && requested.from >= access.filters.from
            && requested.to <= access.filters.to
        {
            effective = requested.clone();
        }
        let mut publisher_actor: Option<ExecutiveActor> = None;
        if let Some(share) = &access.share
            && share.mode == "distribution"
        {
            let reader: ExecutiveActor =
                serde_json::from_str(&share.publisher_json).map_err(|_| store_invalid())?;
            self.ports
                .require_author(&reader, "executive.data.distribute")
                .await?;
            publisher_actor = Some(reader);
        }
        let reader = publisher_actor.as_ref().unwrap_or(actor);

        // Dedup by metricKey, first widget wins (JS Map insertion order).
        let mut seen: HashSet<String> = HashSet::new();
        let mut unique: Vec<&Widget> = Vec::new();
        for widget in &access.definition.widgets {
            if seen.insert(metric_key(&widget.metric, widget.breakdown.as_deref())) {
                unique.push(widget);
            }
        }
        let mut metrics = Map::new();
        for widget in unique {
            let key = metric_key(&widget.metric, widget.breakdown.as_deref());
            let value = match self
                .ports
                .query_metric(
                    reader,
                    &widget.metric,
                    &effective,
                    widget.breakdown.as_deref(),
                )
                .await
            {
                Ok(data) => data,
                Err(error) => {
                    self.unavailable(&widget.metric, error, "refresh", &effective.currency)
                }
            };
            metrics.insert(key, value);
        }
        let mut comparisons = Map::new();
        for widget in access
            .definition
            .widgets
            .iter()
            .filter(|w| w.compare_period.is_some())
        {
            let key = widget.id.clone();
            let value = match self.query_comparison(reader, widget, &effective).await {
                Ok(data) => data,
                Err(error) => {
                    self.unavailable(&widget.metric, error, "comparison", &effective.currency)
                }
            };
            comparisons.insert(key, value);
        }

        self.ports.current_authority(actor).await?;
        if publisher_actor.is_some() {
            self.ports
                .require_author(reader, "executive.data.distribute")
                .await?;
        }
        let fresh = self.report_access(actor, id).await?;
        let version_changed = fresh
            .share
            .as_ref()
            .map(|s| s.version)
            .ne(&access.share.as_ref().map(|s| s.version))
            || fresh.report.version != access.report.version;
        if version_changed {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "REPORT_CHANGED",
                "Report access or design changed. Refresh to continue.",
            ));
        }
        let mut documents = Map::new();
        for widget in access
            .definition
            .widgets
            .iter()
            .filter(|w| w.kind == "html")
        {
            let key = metric_key(&widget.metric, widget.breakdown.as_deref());
            let data = metrics.get(&key).cloned().unwrap_or(Value::Null);
            let widget_value = serde_json::to_value(widget).map_err(|_| store_invalid())?;
            documents.insert(
                widget.id.clone(),
                self.ports
                    .html_widget_document(&widget_value, &data, &access.definition.accent),
            );
        }
        Ok(json!({
            "metrics": Value::Object(metrics),
            "comparisons": Value::Object(comparisons),
            "documents": Value::Object(documents),
            "updatedAt": self.now(),
            "version": access.report.version,
            "shareVersion": access.share.as_ref().map_or(0, |s| s.version),
            "mode": access.share.as_ref().map_or("owner", |s| s.mode.as_str()),
        }))
    }

    async fn query_comparison(
        &self,
        reader: &ExecutiveActor,
        widget: &Widget,
        filters: &Filters,
    ) -> Result<Value, BusinessError> {
        if !self.ports.metric_supports_comparison(&widget.metric) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "COMPARISON_UNAVAILABLE",
                "This metric does not support period comparison.",
            ));
        }
        let previous = previous_period(filters)?;
        self.ports
            .query_metric(
                reader,
                &widget.metric,
                &previous,
                widget.breakdown.as_deref(),
            )
            .await
    }

    /// TS catch mapping: a `BusinessRuleError` keeps its message as
    /// `unavailable`; anything else becomes the generic `failed` reason.
    fn unavailable(
        &self,
        metric: &str,
        error: BusinessError,
        phase: &str,
        currency: &str,
    ) -> Value {
        let denied = error.kind != FailureKind::Unavailable;
        let reason: &str = if denied {
            error.message
        } else if phase == "comparison" {
            "The comparison period could not be refreshed. Try again."
        } else {
            "This metric could not be refreshed. Try again."
        };
        self.ports.metric_unavailable(
            metric,
            reason,
            if denied { "unavailable" } else { "failed" },
            currency,
            self.now(),
        )
    }

    pub async fn recipients(
        &self,
        actor: &ExecutiveActor,
        id: &str,
        q: &str,
    ) -> Result<Value, BusinessError> {
        let access = self.report_access(actor, id).await?;
        if !access.owner || !self.ports.has_permission(actor, "executive.report.share") {
            return Err(missing());
        }
        let now = self.now();
        let rows = self
            .repository
            .recipients(&actor.company_id, &actor.user_id, q, now, now, now, now)
            .await?;
        Ok(Value::Array(
            rows.into_iter()
                .map(|r| json!({"id": r.id, "name": r.name}))
                .collect(),
        ))
    }

    async fn preview_assignments(
        &self,
        actor: &ExecutiveActor,
        id: &str,
        recipient_id: &str,
    ) -> Result<Vec<Value>, BusinessError> {
        let access = self.report_access(actor, id).await?;
        if !access.owner || !self.ports.has_permission(actor, "executive.report.share") {
            return Err(missing());
        }
        let now = self.now();
        if !self
            .repository
            .preview_assignment_effect(&actor.company_id, recipient_id, now)
            .await?
        {
            return Ok(Vec::new());
        }
        let rows = self
            .repository
            .preview_assignment_rows(&actor.company_id, recipient_id, now, now, now, now)
            .await?;
        let role_names: Vec<String> = rows.iter().map(|r| r.role.clone()).collect();
        let roles = self.ports.iam_roles(&actor.company_id, &role_names).await?;
        let current_ids: HashSet<String> = self
            .repository
            .preview_current_rows(&actor.company_id, recipient_id, now)
            .await?
            .into_iter()
            .collect();
        let mut previews = Vec::new();
        for row in rows {
            let Some(role) = roles.get(&row.role) else {
                continue;
            };
            if !role.scopes.contains(&row.scope_kind) {
                continue;
            }
            let scope = scope_label(
                &row.scope_kind,
                row.scope_name.as_deref(),
                row.scope_branch_name.as_deref(),
            );
            previews.push(json!({
                "id": row.id,
                "label": format!("{} · {}", role.name, scope),
                "scope": scope,
                "role": role.name,
                "current": current_ids.contains(&row.id),
            }));
        }
        Ok(previews)
    }

    pub async fn recipient_preview_contexts(
        &self,
        actor: &ExecutiveActor,
        id: &str,
        recipient_id: &str,
    ) -> Result<Value, BusinessError> {
        Ok(Value::Array(
            self.preview_assignments(actor, id, recipient_id).await?,
        ))
    }

    pub async fn ownership_candidates(
        &self,
        actor: &ExecutiveActor,
        id: &str,
    ) -> Result<Value, BusinessError> {
        let access = self.report_access(actor, id).await?;
        if !access.owner || !self.ports.has_permission(actor, "executive.report.share") {
            return Err(missing());
        }
        let now = self.now();
        let rows = self
            .repository
            .ownership_rows(&actor.company_id, &actor.user_id, now, now, now, now)
            .await?;
        let role_names: Vec<String> = rows.iter().map(|r| r.preview.role.clone()).collect();
        let roles = self.ports.iam_roles(&actor.company_id, &role_names).await?;
        let current_ids: HashSet<String> = if rows.is_empty() {
            HashSet::new()
        } else {
            let ids: Vec<String> = rows.iter().map(|r| r.preview.id.clone()).collect();
            self.repository
                .ownership_active_contexts(&actor.company_id, now, ids)
                .await?
                .into_iter()
                .collect()
        };
        let mut order: Vec<String> = Vec::new();
        let mut people: HashMap<String, Value> = HashMap::new();
        for row in &rows {
            let Some(role) = roles.get(&row.preview.role) else {
                continue;
            };
            if !role.scopes.contains(&row.preview.scope_kind) {
                continue;
            }
            let scope = scope_label(
                &row.preview.scope_kind,
                row.preview.scope_name.as_deref(),
                row.preview.scope_branch_name.as_deref(),
            );
            let entry = people.entry(row.user_id.clone()).or_insert_with(|| {
                order.push(row.user_id.clone());
                json!({"id": row.user_id, "name": row.legal_name, "contexts": []})
            });
            entry["contexts"]
                .as_array_mut()
                .expect("contexts array")
                .push(json!({
                    "id": row.preview.id,
                    "label": format!("{} · {}", role.name, scope),
                    "role": role.name,
                    "scope": scope,
                    "current": current_ids.contains(&row.preview.id),
                }));
        }
        let shares = self.repository.ownership_shares(id).await?;
        if shares.len() > 500 {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "TRANSFER_SHARE_LIMIT",
                "Revoke some shares before transferring this report.",
            ));
        }
        Ok(json!({
            "people": order.iter().map(|key| people[key].clone()).collect::<Vec<_>>(),
            "shares": shares.iter().map(|s| json!({"id": s.id, "version": s.version})).collect::<Vec<_>>(),
        }))
    }

    pub async fn generation_history(
        &self,
        actor: &ExecutiveActor,
        id: &str,
    ) -> Result<Value, BusinessError> {
        let access = self.report_access(actor, id).await?;
        if !access.can_edit {
            return Ok(json!([]));
        }
        let mut jobs = self
            .repository
            .generation_history(id, &actor.user_id, &actor.assignment_id, &actor.scope_key())
            .await?;
        jobs.reverse();
        let mut history = Vec::with_capacity(jobs.len());
        for job in jobs {
            let proposal = match &job.proposal_json {
                None => Value::Null,
                Some(text) => {
                    let value: Value = serde_json::from_str(text).map_err(|_| store_invalid())?;
                    parse_proposal(&value)?
                }
            };
            history.push(json!({
                "id": job.id,
                "question": job.question,
                "state": job.state,
                "proposal": proposal,
                "error": job.error,
                "createdAt": job.created_at,
            }));
        }
        Ok(Value::Array(history))
    }

    /// `GET /{id}/context` gate: route-level `requireAuthor`, then the TS
    /// `canEdit` check, then the composition AI-context port.
    pub async fn ai_context(
        &self,
        actor: &ExecutiveActor,
        id: &str,
    ) -> Result<Value, BusinessError> {
        self.ports
            .require_author(actor, "executive.report.create")
            .await?;
        let access = self.report_access(actor, id).await?;
        if !access.can_edit {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "REPORT_READ_ONLY",
                "Only report authors can inspect AI context.",
            ));
        }
        self.ports
            .executive_ai_context(actor, &access.filters)
            .await
    }
}

fn system_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Router-facing backend: resolves the actor through the composition ports,
/// then runs the matching read. The Postgres composition is
/// [`crate::adapters::executive_report_pg::PgExecutiveReportBackend`].
pub trait ExecutiveReportBackend: Send + Sync {
    fn library<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
    ) -> ExecutiveReportFuture<'a, Value>;
    fn view<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
    ) -> ExecutiveReportFuture<'a, Value>;
    fn data<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
        filters: Option<Filters>,
    ) -> ExecutiveReportFuture<'a, Value>;
    fn context<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
    ) -> ExecutiveReportFuture<'a, Value>;
    fn jobs<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
    ) -> ExecutiveReportFuture<'a, Value>;
    #[allow(clippy::too_many_arguments)]
    fn recipients<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
        q: &'a str,
    ) -> ExecutiveReportFuture<'a, Value>;
    fn preview_contexts<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
        recipient_id: &'a str,
    ) -> ExecutiveReportFuture<'a, Value>;
    fn transfer_candidates<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
    ) -> ExecutiveReportFuture<'a, Value>;
}

impl<R: ExecutiveReportRepository> ExecutiveReportBackend for ExecutiveReportService<R> {
    fn library<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
    ) -> ExecutiveReportFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.ports.resolve_actor(headers, host, slug).await?;
            self.report_library(&actor).await
        })
    }

    fn view<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
    ) -> ExecutiveReportFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.ports.resolve_actor(headers, host, slug).await?;
            self.report_view(&actor, id).await
        })
    }

    fn data<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
        filters: Option<Filters>,
    ) -> ExecutiveReportFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.ports.resolve_actor(headers, host, slug).await?;
            self.report_data(&actor, id, filters).await
        })
    }

    fn context<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
    ) -> ExecutiveReportFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.ports.resolve_actor(headers, host, slug).await?;
            self.ai_context(&actor, id).await
        })
    }

    fn jobs<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
    ) -> ExecutiveReportFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.ports.resolve_actor(headers, host, slug).await?;
            self.generation_history(&actor, id).await
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn recipients<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
        q: &'a str,
    ) -> ExecutiveReportFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.ports.resolve_actor(headers, host, slug).await?;
            self.recipients(&actor, id, q).await
        })
    }

    fn preview_contexts<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
        recipient_id: &'a str,
    ) -> ExecutiveReportFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.ports.resolve_actor(headers, host, slug).await?;
            self.recipient_preview_contexts(&actor, id, recipient_id)
                .await
        })
    }

    fn transfer_candidates<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        slug: &'a str,
        id: &'a str,
    ) -> ExecutiveReportFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.ports.resolve_actor(headers, host, slug).await?;
            self.ownership_candidates(&actor, id).await
        })
    }
}

#[derive(Clone)]
pub struct ExecutiveReportHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company: String,
    #[allow(dead_code)]
    pub origin: String,
    pub backend: Arc<dyn ExecutiveReportBackend>,
}

pub struct ExecutiveReportHttpState {
    targets: BTreeMap<(String, String, String), ExecutiveReportHttpTarget>,
}

impl ExecutiveReportHttpState {
    pub fn new(targets: Vec<ExecutiveReportHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.company.is_empty()
                || !valid_origin(&target.host, &target.origin)
                || configured
                    .insert(
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.company.clone(),
                        ),
                        target,
                    )
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "EXECUTIVE_REPORT_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

fn missing_target() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn target<'a>(
    state: &'a ExecutiveReportHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ExecutiveReportHttpTarget, BusinessError> {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty())
        .ok_or_else(missing_target)?;
    let mut companies = headers.get_all("x-erpx-context-company").iter();
    let requested = companies.next();
    if companies.next().is_some() {
        return Err(missing_target());
    }
    if let Some(value) = requested {
        let company = value.to_str().map_err(|_| missing_target())?;
        return state
            .targets
            .get(&(host.to_owned(), slug.to_owned(), company.to_owned()))
            .ok_or_else(missing_target);
    }
    let mut candidates = state
        .targets
        .iter()
        .filter(|((h, s, _), _)| h == host && s == slug);
    let (_, found) = candidates.next().ok_or_else(missing_target)?;
    if candidates.next().is_some() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_COMPANY_REQUIRED",
            "Select the Company before reading this Holding workspace.",
        ));
    }
    Ok(found)
}

/// Raw query pairs preserving duplicates: `get` mirrors
/// `URLSearchParams.get` (first value), iteration mirrors
/// `Object.fromEntries` consumers.
struct RawQuery {
    pairs: Vec<(String, String)>,
}

impl RawQuery {
    fn from_uri(uri: &str) -> Self {
        let query = uri.split_once('?').map_or("", |(_, query)| query);
        let pairs = url::form_urlencoded::parse(query.as_bytes())
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        Self { pairs }
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn has(&self, name: &str) -> bool {
        self.pairs.iter().any(|(key, _)| key == name)
    }
}

/// Explicit GET registrations only: no catch-all, so this router merges
/// with the detailed sibling executive routes in PDA. `jobs` stays with
/// the generation router; `events` and evidence stay on TS (no route).
pub fn executive_report_router(
    targets: Vec<ExecutiveReportHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = ExecutiveReportHttpState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/executive",
            get(read_library),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}",
            get(read_view),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/data",
            get(read_data),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/context",
            get(read_context),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/recipients",
            get(read_recipients),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/preview-contexts",
            get(read_preview_contexts),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/transfer-candidates",
            get(read_transfer_candidates),
        )
        .with_state(Arc::new(state)))
}

async fn finish(result: Result<Value, BusinessError>, holding_slug: &str) -> Response {
    match result {
        Ok(mut data) => {
            // TS wraps every payload in `canonicalDestinationLinks({data})`;
            // the fallback prefix list is the domain-shared implementation.
            canonicalize_links(&mut data, holding_slug);
            bounded(data)
        }
        Err(error) => error_response(error),
    }
}

async fn read_library(
    State(state): State<Arc<ExecutiveReportHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let finish_slug = slug.clone();
    let result = async move {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        let host = target.host.clone();
        target.backend.library(&headers, &host, &slug).await
    }
    .await;
    finish(result, &finish_slug).await
}

async fn read_view(
    State(state): State<Arc<ExecutiveReportHttpState>>,
    Path((slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let finish_slug = slug.clone();
    let result = async move {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        let host = target.host.clone();
        target.backend.view(&headers, &host, &slug, &report_id).await
    }
    .await;
    finish(result, &finish_slug).await
}

async fn read_data(
    State(state): State<Arc<ExecutiveReportHttpState>>,
    Path((slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let finish_slug = slug.clone();
    let result = async move {
        let uri = request.uri().to_string();
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        let host = target.host.clone();
        let query = RawQuery::from_uri(&uri);
        let filters = if query.has("from") {
            Some(parse_filters_query(
                query.pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())),
            )?)
        } else {
            None
        };
        target
            .backend
            .data(&headers, &host, &slug, &report_id, filters)
            .await
    }
    .await;
    finish(result, &finish_slug).await
}

async fn read_context(
    State(state): State<Arc<ExecutiveReportHttpState>>,
    Path((slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let finish_slug = slug.clone();
    let result = async move {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        let host = target.host.clone();
        target
            .backend
            .context(&headers, &host, &slug, &report_id)
            .await
    }
    .await;
    finish(result, &finish_slug).await
}

async fn read_recipients(
    State(state): State<Arc<ExecutiveReportHttpState>>,
    Path((slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let finish_slug = slug.clone();
    let result = async move {
        let uri = request.uri().to_string();
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        let host = target.host.clone();
        let query = RawQuery::from_uri(&uri);
        let q: String = query.get("q").unwrap_or("").chars().take(100).collect();
        target
            .backend
            .recipients(&headers, &host, &slug, &report_id, &q)
            .await
    }
    .await;
    finish(result, &finish_slug).await
}

async fn read_preview_contexts(
    State(state): State<Arc<ExecutiveReportHttpState>>,
    Path((slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let finish_slug = slug.clone();
    let result = async move {
        let uri = request.uri().to_string();
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        let host = target.host.clone();
        let query = RawQuery::from_uri(&uri);
        let recipient_id = query.get("recipientId").unwrap_or("").to_owned();
        target
            .backend
            .preview_contexts(&headers, &host, &slug, &report_id, &recipient_id)
            .await
    }
    .await;
    finish(result, &finish_slug).await
}

async fn read_transfer_candidates(
    State(state): State<Arc<ExecutiveReportHttpState>>,
    Path((slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let finish_slug = slug.clone();
    let result = async move {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        let host = target.host.clone();
        target
            .backend
            .transfer_candidates(&headers, &host, &slug, &report_id)
            .await
    }
    .await;
    finish(result, &finish_slug).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    const NOW: i64 = 1_800_000_000_000;

    fn actor(user: &str, perms: &[&str]) -> ExecutiveActor {
        ExecutiveActor {
            company_id: "company-1".into(),
            user_id: user.into(),
            assignment_id: format!("asg-{user}"),
            branch_id: None,
            department_id: None,
            holding_id: "hold-1".into(),
            holding_slug: "acme".into(),
            holding_name: "Acme".into(),
            role: "executive".into(),
            permissions: perms.iter().map(|p| p.to_string()).collect(),
            iam: Some(IamSnapshot {
                permissions: Vec::new(),
                role_revision: Some(7),
                identity_version: Some(3),
            }),
        }
    }

    fn owner_actor() -> ExecutiveActor {
        actor(
            "owner-1",
            &[
                "executive.report.edit",
                "executive.report.share",
                "executive.report.create",
            ],
        )
    }

    fn definition_text(title: &str) -> String {
        json!({
            "title": title,
            "widgets": [
                {"id": "w1", "title": "Sales", "metric": "invoiced-sales"},
                {"id": "w1-dup", "title": "Sales again", "metric": "invoiced-sales"},
                {"id": "w2", "title": "Stock", "metric": "available-stock", "breakdown": "warehouse", "comparePeriod": "previous-period"},
                {"id": "w3", "title": "People", "metric": "headcount", "kind": "html"}
            ]
        })
        .to_string()
    }

    fn filters_text(from: &str, to: &str) -> String {
        json!({"from": from, "to": to, "currency": "THB"}).to_string()
    }

    fn report_row() -> ReportRow {
        ReportRow {
            id: "report-1".into(),
            company_id: "company-1".into(),
            owner_id: "owner-1".into(),
            definition_json: definition_text("Owner title"),
            filters_json: filters_text("2026-01-01", "2026-12-31"),
            version: 4,
            updated_at: 123,
        }
    }

    fn share_row(role: &str, mode: &str, recipient: &str) -> ShareRow {
        ShareRow {
            id: "share-1".into(),
            report_id: "report-1".into(),
            company_id: "company-1".into(),
            recipient_id: recipient.into(),
            recipient_name: "Viewer One".into(),
            role: role.into(),
            mode: mode.into(),
            widget_ids_json: "[\"w1\"]".into(),
            definition_json: definition_text("Shared title"),
            filters_json: filters_text("2026-02-01", "2026-03-31"),
            publisher_json: "{}".into(),
            expires_at: None,
            revoked_at: None,
            version: 2,
        }
    }

    fn preview_row(
        id: &str,
        role: &str,
        scope_kind: &str,
        scope_name: Option<&str>,
    ) -> PreviewAssignmentRow {
        PreviewAssignmentRow {
            id: id.into(),
            role: role.into(),
            modules_json: "[]".into(),
            company_id: "company-1".into(),
            branch_id: None,
            version: 1,
            valid_until: NOW + 1000,
            scope_kind: scope_kind.into(),
            scope_node_id: None,
            scope_name: scope_name.map(str::to_owned),
            scope_slug: None,
            scope_branch_id: None,
            scope_branch_name: None,
            scope_branch_slug: None,
        }
    }

    #[derive(Default)]
    struct FakeRepo {
        report: Option<ReportRow>,
        share: Option<ShareRow>,
        shared_effect: bool,
        shares: Vec<ShareRow>,
        revisions: Vec<RevisionRow>,
        library: Vec<LibraryRow>,
        setup: Vec<AccessSetupRow>,
        recipients: Vec<RecipientRow>,
        preview_effect: bool,
        preview_rows: Vec<PreviewAssignmentRow>,
        current: Vec<String>,
        ownership: Vec<OwnershipCandidateRow>,
        active_contexts: Vec<String>,
        ownership_shares: Vec<ShareRefRow>,
        jobs: Vec<GenerationJobRow>,
        seen_recipient_q: Arc<Mutex<Vec<String>>>,
    }

    impl ExecutiveReportRepository for FakeRepo {
        fn report_access_row<'a>(
            &'a self,
            id: &'a str,
            _company_id: &'a str,
        ) -> ExecutiveReportFuture<'a, Option<ReportRow>> {
            Box::pin(async move {
                Ok(match &self.report {
                    Some(report) if report.id == id => Some(report.clone()),
                    _ => None,
                })
            })
        }
        fn report_access_share<'a>(
            &'a self,
            id: &'a str,
            _c: &'a str,
            user_id: &'a str,
            _now: i64,
        ) -> ExecutiveReportFuture<'a, Option<ShareRow>> {
            Box::pin(async move {
                Ok(self
                    .share
                    .clone()
                    .filter(|share| share.report_id == id && share.recipient_id == user_id))
            })
        }
        fn shared_report_effect<'a>(
            &'a self,
            _c: &'a str,
            _u: &'a str,
        ) -> ExecutiveReportFuture<'a, bool> {
            Box::pin(async move { Ok(self.shared_effect) })
        }
        fn view_shares<'a>(&'a self, _id: &'a str) -> ExecutiveReportFuture<'a, Vec<ShareRow>> {
            Box::pin(async move { Ok(self.shares.clone()) })
        }
        fn view_revisions<'a>(
            &'a self,
            _id: &'a str,
        ) -> ExecutiveReportFuture<'a, Vec<RevisionRow>> {
            Box::pin(async move { Ok(self.revisions.clone()) })
        }
        fn library_rows<'a>(
            &'a self,
            _u: &'a str,
            _n: i64,
            _c: &'a str,
            _u2: &'a str,
            _a: i64,
        ) -> ExecutiveReportFuture<'a, Vec<LibraryRow>> {
            Box::pin(async move { Ok(self.library.clone()) })
        }
        fn library_access_setup<'a>(
            &'a self,
            _a: i64,
            _b: i64,
            _c: i64,
            _co: &'a str,
        ) -> ExecutiveReportFuture<'a, Vec<AccessSetupRow>> {
            Box::pin(async move { Ok(self.setup.clone()) })
        }
        #[allow(clippy::too_many_arguments)]
        fn recipients<'a>(
            &'a self,
            _c: &'a str,
            _u: &'a str,
            q: &'a str,
            _a: i64,
            _b: i64,
            _cc: i64,
            _d: i64,
        ) -> ExecutiveReportFuture<'a, Vec<RecipientRow>> {
            let seen = self.seen_recipient_q.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(q.to_owned());
                Ok(self.recipients.clone())
            })
        }
        fn preview_assignment_effect<'a>(
            &'a self,
            _c: &'a str,
            _r: &'a str,
            _n: i64,
        ) -> ExecutiveReportFuture<'a, bool> {
            Box::pin(async move { Ok(self.preview_effect) })
        }
        fn preview_assignment_rows<'a>(
            &'a self,
            _c: &'a str,
            _r: &'a str,
            _a: i64,
            _b: i64,
            _cc: i64,
            _d: i64,
        ) -> ExecutiveReportFuture<'a, Vec<PreviewAssignmentRow>> {
            Box::pin(async move { Ok(self.preview_rows.clone()) })
        }
        fn preview_current_rows<'a>(
            &'a self,
            _c: &'a str,
            _r: &'a str,
            _n: i64,
        ) -> ExecutiveReportFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(self.current.clone()) })
        }
        fn ownership_rows<'a>(
            &'a self,
            _c: &'a str,
            _u: &'a str,
            _a: i64,
            _b: i64,
            _cc: i64,
            _d: i64,
        ) -> ExecutiveReportFuture<'a, Vec<OwnershipCandidateRow>> {
            Box::pin(async move { Ok(self.ownership.clone()) })
        }
        fn ownership_active_contexts<'a>(
            &'a self,
            _c: &'a str,
            _n: i64,
            _ids: Vec<String>,
        ) -> ExecutiveReportFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(self.active_contexts.clone()) })
        }
        fn ownership_shares<'a>(
            &'a self,
            _id: &'a str,
        ) -> ExecutiveReportFuture<'a, Vec<ShareRefRow>> {
            Box::pin(async move { Ok(self.ownership_shares.clone()) })
        }
        fn generation_history<'a>(
            &'a self,
            _r: &'a str,
            _u: &'a str,
            _a: &'a str,
            _s: &'a str,
        ) -> ExecutiveReportFuture<'a, Vec<GenerationJobRow>> {
            Box::pin(async move { Ok(self.jobs.clone()) })
        }
    }

    struct FakePorts {
        actors: HashMap<String, ExecutiveActor>,
        authors: HashSet<String>,
        blocked: HashSet<String>,
        query_errors: HashMap<String, BusinessError>,
        supports_comparison: bool,
        roles: BTreeMap<String, IamRoleInfo>,
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl Default for FakePorts {
        fn default() -> Self {
            Self {
                actors: HashMap::new(),
                authors: HashSet::new(),
                blocked: HashSet::new(),
                query_errors: HashMap::new(),
                supports_comparison: true,
                roles: BTreeMap::new(),
                calls: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl ExecutiveReportPorts for FakePorts {
        fn resolve_actor<'a>(
            &'a self,
            headers: &'a HeaderMap,
            _host: &'a str,
            _slug: &'a str,
        ) -> ExecutiveReportFuture<'a, ExecutiveActor> {
            Box::pin(async move {
                let key = headers
                    .get("x-test-actor")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                self.actors.get(key).cloned().ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::Unauthenticated,
                        "UNAUTHENTICATED",
                        "Sign in required.",
                    )
                })
            })
        }
        fn current_authority<'a>(
            &'a self,
            actor: &'a ExecutiveActor,
        ) -> ExecutiveReportFuture<'a, ()> {
            let calls = self.calls.clone();
            let user = actor.user_id.clone();
            Box::pin(async move {
                calls.lock().unwrap().push(format!("current:{user}"));
                Ok(())
            })
        }
        fn can_author<'a>(&'a self, actor: &'a ExecutiveActor) -> ExecutiveReportFuture<'a, bool> {
            Box::pin(async move { Ok(self.authors.contains(&actor.user_id)) })
        }
        fn require_author<'a>(
            &'a self,
            actor: &'a ExecutiveActor,
            permission: &'a str,
        ) -> ExecutiveReportFuture<'a, ()> {
            let calls = self.calls.clone();
            let user = actor.user_id.clone();
            let permission = permission.to_owned();
            Box::pin(async move {
                calls
                    .lock()
                    .unwrap()
                    .push(format!("require:{user}:{permission}"));
                if self.blocked.contains(&user) {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "EXECUTIVE_AUTHOR_REQUIRED",
                        "Executive authoring requires an active Level 1 or Level 2 engagement.",
                    ));
                }
                Ok(())
            })
        }
        fn executive_eligible<'a>(
            &'a self,
            actor: &'a ExecutiveActor,
        ) -> ExecutiveReportFuture<'a, bool> {
            Box::pin(async move { Ok(self.authors.contains(&actor.user_id)) })
        }
        fn has_permission(&self, actor: &ExecutiveActor, permission: &str) -> bool {
            actor
                .effective_permissions()
                .iter()
                .any(|p| p == permission)
        }
        fn metric_catalog<'a>(
            &'a self,
            _actor: &'a ExecutiveActor,
        ) -> ExecutiveReportFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id": "invoiced-sales", "available": true})]) })
        }
        fn query_metric<'a>(
            &'a self,
            actor: &'a ExecutiveActor,
            metric: &'a str,
            filters: &'a Filters,
            breakdown: Option<&'a str>,
        ) -> ExecutiveReportFuture<'a, Value> {
            let calls = self.calls.clone();
            Box::pin(async move {
                calls.lock().unwrap().push(format!(
                    "query:{}:{}:{}..{}:{}",
                    actor.user_id,
                    metric,
                    filters.from,
                    filters.to,
                    breakdown.unwrap_or("-")
                ));
                if let Some(error) = self.query_errors.get(metric) {
                    return Err(error.clone());
                }
                Ok(json!({"metric": metric, "total": "5"}))
            })
        }
        fn metric_supports_comparison(&self, _metric: &str) -> bool {
            self.supports_comparison
        }
        fn metric_unavailable(
            &self,
            metric: &str,
            reason: &str,
            status: &str,
            currency: &str,
            now: i64,
        ) -> Value {
            json!({"metric": metric, "reason": reason, "status": status, "currency": currency, "now": now})
        }
        fn html_widget_document(&self, widget: &Value, data: &Value, accent: &str) -> Value {
            json!({"htmlFor": widget["id"], "accent": accent, "data": data})
        }
        fn iam_roles<'a>(
            &'a self,
            _company_id: &'a str,
            roles: &'a [String],
        ) -> ExecutiveReportFuture<'a, BTreeMap<String, IamRoleInfo>> {
            Box::pin(async move {
                Ok(self
                    .roles
                    .iter()
                    .filter(|(role, _)| roles.contains(role))
                    .map(|(role, info)| (role.clone(), info.clone()))
                    .collect())
            })
        }
        fn executive_coverage(&self) -> Value {
            json!({"coverage": "fake"})
        }
        fn executive_ai_context<'a>(
            &'a self,
            actor: &'a ExecutiveActor,
            filters: &'a Filters,
        ) -> ExecutiveReportFuture<'a, Value> {
            Box::pin(async move {
                Ok(json!({
                    "scope": {"companyId": actor.company_id, "role": actor.role},
                    "filters": serde_json::to_value(filters).unwrap_or(Value::Null),
                }))
            })
        }
    }

    fn ports_with(actors: Vec<ExecutiveActor>) -> FakePorts {
        let mut ports = FakePorts::default();
        for actor in actors {
            ports.authors.insert(actor.user_id.clone());
            ports.actors.insert(actor.user_id.clone(), actor);
        }
        ports
    }

    async fn start(
        repo: FakeRepo,
        ports: FakePorts,
    ) -> (std::net::SocketAddr, Arc<Mutex<Vec<String>>>) {
        let (addr, calls, _backend) = start_full(repo, ports).await;
        (addr, calls)
    }

    async fn start_full(
        repo: FakeRepo,
        ports: FakePorts,
    ) -> (
        std::net::SocketAddr,
        Arc<Mutex<Vec<String>>>,
        Arc<dyn ExecutiveReportBackend>,
    ) {
        let calls = ports.calls.clone();
        let service = ExecutiveReportService::with_clock(repo, Arc::new(ports), || NOW);
        let backend: Arc<dyn ExecutiveReportBackend> = Arc::new(service);
        let router = executive_report_router(vec![ExecutiveReportHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            company: "company-1".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr, calls, backend)
    }

    /// `jobs` is served by the generation router, not this one; the
    /// service gate/reversal behavior is asserted on the backend directly.
    async fn jobs_for(
        backend: &Arc<dyn ExecutiveReportBackend>,
        user: &str,
    ) -> Result<Value, BusinessError> {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "acme.example.test".parse().unwrap());
        headers.insert(
            header::HeaderName::from_static("x-test-actor"),
            user.parse().unwrap(),
        );
        backend
            .jobs(&headers, "acme.example.test", "acme", "report-1")
            .await
    }

    async fn get(addr: std::net::SocketAddr, path: &str, user: &str) -> (u16, Value, String) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let raw = format!(
            "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nx-test-actor: {user}\r\nConnection: close\r\n\r\n"
        );
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(Value::Null),
            text,
        )
    }

    fn owner_repo() -> FakeRepo {
        FakeRepo {
            report: Some(report_row()),
            shared_effect: true,
            shares: vec![share_row("viewer", "recipient", "viewer-1")],
            revisions: vec![RevisionRow {
                version: 3,
                created_at: 900,
            }],
            library: vec![LibraryRow {
                report: report_row(),
                shared_definition: Some(definition_text("Shared title")),
            }],
            setup: vec![AccessSetupRow {
                id: "p1".into(),
                name: "Prim".into(),
                level: 1,
                ready: true,
            }],
            recipients: vec![RecipientRow {
                id: "u9".into(),
                name: "Nora".into(),
            }],
            preview_effect: true,
            preview_rows: vec![
                preview_row("a1", "executive", "holding", None),
                preview_row("a2", "executive", "branch", Some("HQ Branch")),
                preview_row("a3", "ghost-role", "holding", None),
            ],
            current: vec!["a2".into()],
            ownership_shares: vec![ShareRefRow {
                id: "share-1".into(),
                version: 2,
            }],
            jobs: vec![
                GenerationJobRow {
                    id: "job-2".into(),
                    question: "second".into(),
                    state: "ready".into(),
                    proposal_json: None,
                    error: None,
                    created_at: 200,
                },
                GenerationJobRow {
                    id: "job-1".into(),
                    question: "first".into(),
                    state: "ready".into(),
                    proposal_json: Some(
                        json!({"message": "m", "definition": {"title": "T", "widgets": []}})
                            .to_string(),
                    ),
                    error: None,
                    created_at: 100,
                },
            ],
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn library_and_owner_view() {
        let admin = actor("admin-1", &["iam.manage", "people.read"]);
        let mut ports = ports_with(vec![owner_actor(), admin]);
        ports.roles.insert(
            "executive".into(),
            IamRoleInfo {
                name: "Executive".into(),
                scopes: vec!["holding".into(), "branch".into()],
                permissions: vec![],
            },
        );
        let (addr, _calls) = start(owner_repo(), ports).await;

        let (status, body, text) = get(addr, "/api/v1/holdings/acme/executive", "owner-1").await;
        assert_eq!(status, 200);
        assert!(text.contains("private, no-store"));
        assert_eq!(body["data"]["canCreate"], true);
        assert_eq!(body["data"]["reports"][0]["title"], "Owner title");
        assert_eq!(body["data"]["reports"][0]["widgets"], 4);
        assert_eq!(body["data"]["coverage"], json!({"coverage": "fake"}));
        assert_eq!(body["data"]["accessSetup"], json!([]));

        let (status, body, _) = get(addr, "/api/v1/holdings/acme/executive", "admin-1").await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["accessSetup"][0]["name"], "Prim");
        assert_eq!(body["data"]["accessSetup"][0]["ready"], true);

        let (status, body, _) =
            get(addr, "/api/v1/holdings/acme/executive/report-1", "owner-1").await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["owner"], true);
        assert_eq!(body["data"]["canShare"], true);
        assert_eq!(body["data"]["lockedFilters"], false);
        assert_eq!(body["data"]["shares"][0]["recipientId"], "viewer-1");
        assert_eq!(body["data"]["revisions"][0]["version"], 3);
        assert_eq!(body["data"]["definition"]["title"], "Owner title");
    }

    #[tokio::test]
    async fn shared_view_and_missing_gates() {
        let viewer = actor("viewer-1", &[]);
        let stranger = actor("stranger-1", &[]);
        let mut repo = owner_repo();
        repo.share = Some(share_row("viewer", "recipient", "viewer-1"));
        let (addr, _calls) = start(repo, ports_with(vec![viewer, stranger])).await;

        let (status, body, _) =
            get(addr, "/api/v1/holdings/acme/executive/report-1", "viewer-1").await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["lockedFilters"], true);
        assert_eq!(body["data"]["definition"]["title"], "Shared title");
        assert_eq!(body["data"]["shares"], json!([]));
        assert_eq!(body["data"]["revisions"], json!([]));

        let (status, body, _) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1",
            "stranger-1",
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "REPORT_NOT_FOUND");

        let (status, body, _) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-404",
            "viewer-1",
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "REPORT_NOT_FOUND");
    }

    #[tokio::test]
    async fn data_dedup_comparison_and_strict_filters() {
        let (addr, calls) = start(owner_repo(), ports_with(vec![owner_actor()])).await;

        let (status, body, _) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/data?from=2026-01-01&to=2026-01-31&currency=THB",
            "owner-1",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["mode"], "owner");
        assert_eq!(body["data"]["shareVersion"], 0);
        assert!(body["data"]["metrics"]["invoiced-sales"].is_object());
        assert!(
            body["data"]["metrics"]
                .get("invoiced-sales:default")
                .is_none()
        );
        // Comparison runs on the previous same-length window.
        assert_eq!(
            body["data"]["comparisons"]["w2"]["metric"],
            "available-stock"
        );
        assert!(body["data"]["documents"]["w3"].is_object());
        let recorded = calls.lock().unwrap().clone();
        assert!(
            recorded
                .iter()
                .any(|c| c == "query:owner-1:available-stock:2025-12-01..2025-12-31:warehouse"),
            "{recorded:?}"
        );
        assert_eq!(
            recorded
                .iter()
                .filter(|c| c.contains(":invoiced-sales:"))
                .count(),
            1
        );

        let (status, body, _) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/data?from=2026-01-01&bogus=1",
            "owner-1",
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
    }

    #[tokio::test]
    async fn distribution_data_uses_publisher_and_unavailable_fallbacks() {
        let viewer = actor("viewer-1", &[]);
        let publisher = actor("publisher-9", &["executive.data.distribute"]);
        let mut repo = owner_repo();
        let mut share = share_row("viewer", "distribution", "viewer-1");
        share.publisher_json = serde_json::to_string(&publisher).unwrap();
        repo.share = Some(share);
        let mut ports = ports_with(vec![viewer, publisher]);
        ports.query_errors.insert(
            "invoiced-sales".into(),
            BusinessError::new(
                FailureKind::Forbidden,
                "METRIC_FORBIDDEN",
                "Role lacks sales.",
            ),
        );
        ports.query_errors.insert(
            "headcount".into(),
            BusinessError::new(
                FailureKind::Unavailable,
                "METRIC_SOURCE_DOWN",
                "source down",
            ),
        );
        let (addr, calls) = start(repo, ports).await;

        // Requested range is outside the locked share window, so the share
        // filters (2026-02-01..2026-03-31) must be used with the publisher.
        let (status, body, _) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/data?from=2026-01-01&to=2026-01-31&currency=THB",
            "viewer-1",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["mode"], "distribution");
        assert_eq!(
            body["data"]["metrics"]["invoiced-sales"]["status"],
            "unavailable"
        );
        assert_eq!(
            body["data"]["metrics"]["invoiced-sales"]["reason"],
            "Role lacks sales."
        );
        assert_eq!(body["data"]["metrics"]["headcount"]["status"], "failed");
        assert_eq!(
            body["data"]["metrics"]["headcount"]["reason"],
            "This metric could not be refreshed. Try again."
        );
        let recorded = calls.lock().unwrap().clone();
        assert!(
            recorded
                .iter()
                .any(|c| c == "query:publisher-9:invoiced-sales:2026-02-01..2026-03-31:-"),
            "{recorded:?}"
        );
        assert!(
            recorded
                .iter()
                .any(|c| c == "require:publisher-9:executive.data.distribute")
        );
    }

    #[tokio::test]
    async fn recipients_preview_and_transfer_candidates() {
        let no_share = actor(
            "owner-1",
            &["executive.report.edit", "executive.report.create"],
        );
        let mut repo = owner_repo();
        repo.ownership = vec![
            OwnershipCandidateRow {
                preview: preview_row("a1", "executive", "holding", None),
                user_id: "u2".into(),
                legal_name: "Bee Two".into(),
            },
            OwnershipCandidateRow {
                preview: preview_row("a2", "executive", "branch", Some("HQ Branch")),
                user_id: "u2".into(),
                legal_name: "Bee Two".into(),
            },
        ];
        repo.active_contexts = vec!["a2".into()];
        // Owner without executive.report.share is hidden as missing.
        let (denied_addr, _denied_calls) = start(owner_repo(), ports_with(vec![no_share])).await;
        let (status, body, _) = get(
            denied_addr,
            "/api/v1/holdings/acme/executive/report-1/recipients?q=nor",
            "owner-1",
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "REPORT_NOT_FOUND");

        let mut ports = ports_with(vec![owner_actor()]);
        ports.roles.insert(
            "executive".into(),
            IamRoleInfo {
                name: "Executive".into(),
                scopes: vec!["holding".into(), "branch".into()],
                permissions: vec![],
            },
        );
        let seen_q = repo.seen_recipient_q.clone();
        let (addr, _calls) = start(repo, ports).await;

        let (status, body, _) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/recipients?q=nor",
            "owner-1",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"][0]["name"], "Nora");
        assert_eq!(*seen_q.lock().unwrap(), vec!["nor".to_owned()]);

        let (status, body, _) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/preview-contexts?recipientId=u2",
            "owner-1",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"].as_array().unwrap().len(), 2);
        assert_eq!(body["data"][0]["label"], "Executive · Company-wide");
        assert_eq!(body["data"][1]["current"], true);

        let (status, body, _) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/transfer-candidates",
            "owner-1",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["people"][0]["name"], "Bee Two");
        assert_eq!(
            body["data"]["people"][0]["contexts"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(body["data"]["people"][0]["contexts"][1]["current"], true);
        assert_eq!(body["data"]["shares"][0]["id"], "share-1");
    }

    #[tokio::test]
    async fn context_gates_and_unknown_subpaths() {
        let viewer_owner = actor("owner-1", &["executive.report.create"]);
        let mut ports = ports_with(vec![viewer_owner]);
        ports.blocked.insert("blocked-author".into());
        let blocked = actor(
            "blocked-author",
            &["executive.report.create", "executive.report.edit"],
        );
        ports.actors.insert("blocked-author".into(), blocked);
        ports.authors.insert("blocked-author".into());
        let (addr, _calls, backend) = start_full(owner_repo(), ports).await;

        // canEdit false -> empty history (TS returns []).
        let jobs = jobs_for(&backend, "owner-1").await.unwrap();
        assert_eq!(jobs, json!([]));

        // Context gate: author passes requireAuthor, then canEdit blocks.
        let (status, body, _) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/context",
            "owner-1",
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "REPORT_READ_ONLY");

        let (status, body, _) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/context",
            "blocked-author",
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "EXECUTIVE_AUTHOR_REQUIRED");

        // Unknown executive subpaths have no route here (axum 404); the
        // TS handler still serves those paths through the gateway.
        for path in [
            "/api/v1/holdings/acme/executive/report-1/events",
            "/api/v1/holdings/acme/executive/evidence",
            "/api/v1/holdings/acme/executive/report-1/bogus",
        ] {
            let (status, _, _) = get(addr, path, "owner-1").await;
            assert_eq!(status, 404, "{path}");
        }
    }

    #[tokio::test]
    async fn jobs_reversed_with_proposal_and_transfer_share_limit() {
        let mut repo = owner_repo();
        repo.ownership_shares = (0..501)
            .map(|i| ShareRefRow {
                id: format!("s{i}"),
                version: 1,
            })
            .collect();
        let mut ports = ports_with(vec![owner_actor()]);
        ports.roles.insert(
            "executive".into(),
            IamRoleInfo {
                name: "Executive".into(),
                scopes: vec!["holding".into()],
                permissions: vec![],
            },
        );
        let (addr, _calls, backend) = start_full(repo, ports).await;

        let jobs = jobs_for(&backend, "owner-1").await.unwrap();
        assert_eq!(jobs[0]["id"], "job-1");
        assert_eq!(jobs[1]["id"], "job-2");
        assert_eq!(jobs[0]["proposal"]["definition"]["theme"], "midnight");

        let (status, body, _) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/transfer-candidates",
            "owner-1",
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "TRANSFER_SHARE_LIMIT");
    }

    async fn raw_http(addr: std::net::SocketAddr, raw: String) -> String {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn raw_body(resp: &str) -> &str {
        resp.split("\r\n\r\n").nth(1).unwrap_or("")
    }

    fn raw_status(resp: &str) -> u16 {
        resp.lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    const ERR_TARGET: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const ERR_REPORT: &str = r#"{"error":{"code":"REPORT_NOT_FOUND","message":"This report is unavailable or has not been shared with you."}}"#;
    const ERR_UNAUTH: &str =
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in required."}}"#;
    const ERR_READ_ONLY: &str = r#"{"error":{"code":"REPORT_READ_ONLY","message":"Only report authors can inspect AI context."}}"#;
    const ERR_VALIDATION: &str =
        r#"{"error":{"code":"VALIDATION_FAILED","message":"Unexpected key"}}"#;
    const ERR_TRANSFER_LIMIT: &str = r#"{"error":{"code":"TRANSFER_SHARE_LIMIT","message":"Revoke some shares before transferring this report."}}"#;

    fn widget(id: &str, title: &str, metric: &str) -> Value {
        json!({"description": "", "id": id, "kind": "kpi", "metric": metric,
               "section": "Overview", "title": title, "width": "half"})
    }

    fn expected_definition(title: &str) -> Value {
        json!({
            "accent": "violet", "density": "comfortable", "description": "",
            "navigation": "sections", "theme": "midnight", "title": title,
            "widgets": [
                widget("w1", "Sales", "invoiced-sales"),
                widget("w1-dup", "Sales again", "invoiced-sales"),
                {"breakdown": "warehouse", "comparePeriod": "previous-period",
                 "description": "", "id": "w2", "kind": "kpi",
                 "metric": "available-stock", "section": "Overview",
                 "title": "Stock", "width": "half"},
                {"description": "", "id": "w3", "kind": "html", "metric": "headcount",
                 "section": "Overview", "title": "People", "width": "half"},
            ],
        })
    }

    #[tokio::test]
    async fn success_bodies_are_byte_exact() {
        let (addr, _calls, backend) = start_full(owner_repo(), ports_with(vec![owner_actor()])).await;

        let (status, _, text) = get(addr, "/api/v1/holdings/acme/executive", "owner-1").await;
        assert_eq!(status, 200);
        assert!(text.contains("cache-control: private, no-store"));
        let expected = json!({"data": {
            "accessSetup": [], "canCreate": true,
            "catalog": [{"available": true, "id": "invoiced-sales"}],
            "coverage": {"coverage": "fake"}, "eligible": true,
            "reports": [{"description": "", "id": "report-1", "owner": true,
                         "shared": true, "theme": "midnight", "title": "Owner title",
                         "updatedAt": 123, "version": 4, "widgets": 4}],
        }});
        assert_eq!(raw_body(&text), serde_json::to_string(&expected).unwrap());

        let (status, _, text) =
            get(addr, "/api/v1/holdings/acme/executive/report-1", "owner-1").await;
        assert_eq!(status, 200);
        let expected = json!({"data": {
            "canEdit": true, "canShare": true, "definitionVersion": 1,
            "definition": expected_definition("Owner title"),
            "filters": {"currency": "THB", "from": "2026-01-01", "to": "2026-12-31"},
            "id": "report-1", "lockedFilters": false, "owner": true,
            "revisions": [{"createdAt": 900, "version": 3}],
            "shares": [{"expiresAt": null, "id": "share-1", "mode": "recipient",
                        "name": "Viewer One", "recipientId": "viewer-1",
                        "role": "viewer", "version": 2, "widgetIds": ["w1"]}],
            "updatedAt": 123, "version": 4,
        }});
        assert_eq!(raw_body(&text), serde_json::to_string(&expected).unwrap());

        let (status, _, text) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/data?from=2026-01-01&to=2026-01-31&currency=THB",
            "owner-1",
        )
        .await;
        assert_eq!(status, 200);
        let hit = |metric: &str| json!({"metric": metric, "total": "5"});
        let expected = json!({"data": {
            "comparisons": {"w2": hit("available-stock")},
            "documents": {"w3": {"accent": "violet", "data": hit("headcount"), "htmlFor": "w3"}},
            "metrics": {"available-stock:warehouse": hit("available-stock"),
                        "headcount": hit("headcount"), "invoiced-sales": hit("invoiced-sales")},
            "mode": "owner", "shareVersion": 0, "updatedAt": NOW, "version": 4,
        }});
        assert_eq!(raw_body(&text), serde_json::to_string(&expected).unwrap());

        let (status, _, text) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/recipients?q=nor",
            "owner-1",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(raw_body(&text), r#"{"data":[{"id":"u9","name":"Nora"}]}"#);

        let jobs = jobs_for(&backend, "owner-1").await.unwrap();
        let expected = json!([
            {"createdAt": 100, "error": null, "id": "job-1", "question": "first",
             "proposal": {"definition": {"accent": "violet", "density": "comfortable",
                            "description": "", "navigation": "sections",
                            "theme": "midnight", "title": "T", "widgets": []},
                          "followUps": [], "message": "m"},
             "state": "ready"},
            {"createdAt": 200, "error": null, "id": "job-2", "proposal": null,
             "question": "second", "state": "ready"},
        ]);
        assert_eq!(jobs, expected);
    }

    #[tokio::test]
    async fn error_bodies_are_byte_exact_and_post_is_405() {
        let viewer_owner = actor("owner-1", &["executive.report.create"]);
        let (addr, _calls) = start(owner_repo(), ports_with(vec![viewer_owner])).await;

        let resp = raw_http(
            addr,
            "GET /api/v1/holdings/acme/executive HTTP/1.1\r\nHost: evil.example.test\r\n\
             x-test-actor: owner-1\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        assert_eq!(raw_status(&resp), 404);
        assert_eq!(raw_body(&resp), ERR_TARGET);

        let resp = raw_http(
            addr,
            "POST /api/v1/holdings/acme/executive HTTP/1.1\r\nHost: acme.example.test\r\n\
             x-test-actor: owner-1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        assert_eq!(raw_status(&resp), 405);
        assert_eq!(raw_body(&resp), "");

        let (status, _, text) = get(addr, "/api/v1/holdings/acme/executive", "ghost").await;
        assert_eq!(status, 401);
        assert_eq!(raw_body(&text), ERR_UNAUTH);

        let (status, _, text) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-404",
            "owner-1",
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(raw_body(&text), ERR_REPORT);

        let (status, _, text) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/context",
            "owner-1",
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(raw_body(&text), ERR_READ_ONLY);

        let (status, _, text) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/data?from=2026-01-01&bogus=1",
            "owner-1",
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(raw_body(&text), ERR_VALIDATION);

        let mut repo = owner_repo();
        repo.ownership_shares = (0..501)
            .map(|i| ShareRefRow {
                id: format!("s{i}"),
                version: 1,
            })
            .collect();
        let owner = actor(
            "owner-1",
            &[
                "executive.report.edit",
                "executive.report.share",
                "executive.report.create",
            ],
        );
        let (addr, _calls) = start(repo, ports_with(vec![owner])).await;
        let (status, _, text) = get(
            addr,
            "/api/v1/holdings/acme/executive/report-1/transfer-candidates",
            "owner-1",
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(raw_body(&text), ERR_TRANSFER_LIMIT);
    }

    #[tokio::test]
    async fn deeper_segments_are_not_routed_and_recipient_q_truncates() {
        let repo = owner_repo();
        let seen_q = repo.seen_recipient_q.clone();
        let (addr, _calls) = start(repo, ports_with(vec![owner_actor()])).await;

        // Explicit routes only: deeper segments under a registered
        // action are no longer dispatched like the TS catch-all; the
        // gateway keeps serving those paths from TS.
        for path in [
            "/api/v1/holdings/acme/executive/report-1/data/extra?from=2026-01-01&to=2026-01-31&currency=THB",
            "/api/v1/holdings/acme/executive/report-1/jobs/anything",
            "/api/v1/holdings/acme/executive/report-1/bogus/extra",
            "/api/v1/holdings/acme/executive/report-1/events/extra",
            "/api/v1/holdings/acme/executive/evidence/invoiced-sales/record-1",
        ] {
            let (status, _, _) = get(addr, path, "owner-1").await;
            assert_eq!(status, 404, "{path}");
        }

        let long_q = "x".repeat(150);
        let (status, _, text) = get(
            addr,
            &format!("/api/v1/holdings/acme/executive/report-1/recipients?q={long_q}"),
            "owner-1",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(raw_body(&text), r#"{"data":[{"id":"u9","name":"Nora"}]}"#);
        assert_eq!(*seen_q.lock().unwrap(), vec!["x".repeat(100)]);
    }

    #[test]
    fn two_companies_one_holding_resolve_by_context_company() {
        let backend: Arc<dyn ExecutiveReportBackend> = Arc::new(
            ExecutiveReportService::with_clock(
                FakeRepo::default(),
                Arc::new(ports_with(vec![owner_actor()])),
                || NOW,
            ),
        );
        let make = |company: &str| ExecutiveReportHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            company: company.into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        let headers = |company: Option<&str>| {
            let mut headers = HeaderMap::new();
            headers.insert(header::HOST, "acme.example.test".parse().unwrap());
            if let Some(company) = company {
                headers.insert(
                    header::HeaderName::from_static("x-erpx-context-company"),
                    company.parse().unwrap(),
                );
            }
            headers
        };
        let state =
            ExecutiveReportHttpState::new(vec![make("company-1"), make("company-2")]).unwrap();
        assert_eq!(
            target(&state, &headers(Some("company-2")), "acme")
                .unwrap()
                .company,
            "company-2"
        );
        assert_eq!(
            target(&state, &headers(Some("company-1")), "acme")
                .unwrap()
                .company,
            "company-1"
        );
        let wrong = match target(&state, &headers(Some("company-9")), "acme") {
            Ok(_) => panic!("wrong company must not resolve"),
            Err(error) => error,
        };
        assert_eq!(wrong.code, "NOT_FOUND");
        let missing = match target(&state, &headers(None), "acme") {
            Ok(_) => panic!("missing company must not resolve"),
            Err(error) => error,
        };
        assert_eq!(missing.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(missing.kind, FailureKind::Conflict);
        assert!(
            ExecutiveReportHttpState::new(vec![make("company-1"), make("company-1")]).is_err()
        );
        let single = ExecutiveReportHttpState::new(vec![make("company-1")]).unwrap();
        assert_eq!(
            target(&single, &headers(None), "acme").unwrap().company,
            "company-1"
        );
    }
}
