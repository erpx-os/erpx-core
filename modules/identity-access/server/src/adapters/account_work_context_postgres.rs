//! Owner Postgres ports for `GET /api/v1/account/work-context`
//! (`WorkContextPorts` + `WorkContextHoldingBinding`), assembled from
//! the identity-owned session/platform/manage readers, the inspector
//! transaction boundary, the Organization workspace-choices owner,
//! and the Workflow selection-audit writer.
//!
//! Two seams are local copies, forced by the crate cycle
//! (work-projection depends on identity-access, so identity cannot
//! import its preference store): the work-role preference store
//! (byte-identical SQL/semantics to
//! work-projection `identity_selection_preferences`) and the pure
//! `initial_work_role` initialization policy. Both are flagged for
//! lead extraction once the cycle breaks. The stored company hint in
//! `access` is a plain Control read (hint only; authority is
//! revalidated by the work-role snapshot) for the same reason.
use super::account_companies::{lock_account_company_sources, read_account_companies};
use super::account_holding_bindings::{ConfiguredAccountHolding, ConfiguredHoldingRegistry};
use super::account_inbound_http::parse_inbound_account_request;
use super::account_sessions::{persistence, verify_session_in_transaction};
use super::account_work_roles::{
    RetainedAccountWorkSelection, lock_account_work_roles, read_account_work_roles,
};
use super::authorized_work::HoldingWorkSourcePreparation;
use super::control_read_plan::{PC_IAM_ROLES_JSON, PC_MANAGE_ERPX_GRANTS};
use super::erpx_manage_authority::{Bind, read_platform_facts, run_plan};
use super::holding_work_context::{HoldingAccountWorkScope, HoldingWorkContextInspector};
use super::native_r3_account_work_context::{HoldingBindingFuture, WorkContextHoldingBinding};
use super::native_r3_quick_access_ports::WorkspaceScope;
use crate::application::account_ports::DeviceProof;
use crate::domain::account_auth::{AccountPolicy, AccountSession};
use crate::domain::native_r3_account_work_context::{
    AccountAccessFacts, ActiveSelection, PlatformFacts, ResolvedScope, SelectionInput, SessionUser,
    WorkContextFuture, WorkContextPorts,
};
use crate::domain::work_context::{
    HoldingWorkspaceRequest, WorkContextRequest, WorkspaceLineageFact,
};
use erpx_organization_server::public::workspace_choices::{HoldingIdentity, PgWorkspaceChoices};
use erpx_organization_server::public::{
    PgOrganizationReader, WorkspaceRouteQuery, read_company_context, resolve_workspace,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgTransactionError, PgUnitOfWork, PgWorkFuture,
    TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, UserId,
};
use erpx_workflow_server::public::work_role_audit::{
    PgWorkRoleSelectionAuditSource, WorkRoleSelectionAudit, lock_work_role_audit_sources,
    write_work_role_selection_audit,
};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_ACCESS_UNAVAILABLE",
        "Unable to read current account access.",
    )
}

fn tx_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => persistence(),
    }
}

/// Bare `Error('UNAUTHENTICATED')` encoding (TS `createIdentitySession`).
fn bare_unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "UNAUTHENTICATED",
    )
}

/// Bare `Error('FORBIDDEN')` encoding: the work-context decision
/// branches on `message == "FORBIDDEN"` only, so the platform port
/// must not surface the ApiError-message form here.
fn bare_forbidden() -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "FORBIDDEN", "FORBIDDEN")
}

fn bare_holding_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "HOLDING_NOT_FOUND",
        "HOLDING_NOT_FOUND",
    )
}

fn workspace_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_UNAVAILABLE",
        "The workspace is temporarily unavailable.",
    )
}

fn workspace_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "WORKSPACE_NOT_FOUND",
        "Workspace not found.",
    )
}

fn company_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "COMPANY_REQUIRED",
        "Choose a Company to continue.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your access or work role changed. Review and choose again.",
    )
}

/// TS `cookieValue`: first `name=` segment (trimmed), strict
/// `decodeURIComponent`, malformed escapes yield `None`.
fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let cookie = headers.get("cookie")?.to_str().ok()?;
    let prefix = format!("{name}=");
    let item = cookie
        .split(';')
        .map(str::trim)
        .find(|part| part.starts_with(&prefix))?;
    let raw = &item[prefix.len()..];
    decode_uri_component(raw)
}

fn decode_uri_component(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = raw.get(index + 1..index + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn header_text(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

/// Holding source fences (composition `RoleSources{context:false}`):
/// work-role sources in write mode. The selection path adds the
/// preference/audit fences in its own preparation struct.
#[derive(Clone)]
struct AccessSources;

impl HoldingWorkSourcePreparation for AccessSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_account_work_roles(&mut *connection, true).await?;
            Ok(())
        })
    }
}

/// Owner Postgres ports over the Control pool, registered Holding
/// pools keyed by slug, the account policy/registry and a clock.
/// `admin_host` marks the admin product host whose provider-context
/// seed participates in platform selection (TS `selection` port).
pub struct PgWorkContextPorts {
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    holdings: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
    pools: BTreeMap<String, DatabasePool>,
    admin_host: Option<String>,
}

impl PgWorkContextPorts {
    pub fn new(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        holdings: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
        pools: Vec<(String, DatabasePool)>,
        admin_host: Option<String>,
    ) -> Result<Self, BusinessError> {
        policy.validate()?;
        let configured: BTreeSet<String> = holdings
            .configured()
            .map(|entry| entry.slug.clone())
            .collect();
        let slugs: Vec<String> = pools.iter().map(|(slug, _)| slug.clone()).collect();
        let unique: BTreeSet<&String> = slugs.iter().collect();
        if unique.len() != slugs.len()
            || slugs.iter().cloned().collect::<BTreeSet<_>>() != configured
        {
            return Err(BusinessError::invalid(
                "WORK_CONTEXT_CONFIGURATION_INVALID",
                "Use exact registered Holding pools.",
            ));
        }
        Ok(Self {
            control,
            policy,
            holdings,
            clock,
            pools: pools.into_iter().collect(),
            admin_host,
        })
    }

    fn now(&self) -> i64 {
        self.clock.now().get()
    }

    fn holding_entry(&self, slug: &str) -> Result<ConfiguredAccountHolding, BusinessError> {
        self.holdings
            .configured()
            .find(|entry| entry.slug == slug)
            .cloned()
            .ok_or_else(workspace_not_found)
    }

    fn holding_host(&self, holding_id: &HoldingId) -> Result<String, BusinessError> {
        self.policy
            .holdings
            .iter()
            .find(|target| {
                target
                    .audience.split(':')
                    .nth(2)
                    .is_some_and(|id| id == holding_id.as_str())
            })
            .map(|target| target.host.clone())
            .ok_or_else(workspace_not_found)
    }

    fn inspector(
        &self,
        entry: &ConfiguredAccountHolding,
    ) -> Result<HoldingWorkContextInspector, BusinessError> {
        let pool = self.pools.get(&entry.slug).ok_or_else(unavailable)?;
        HoldingWorkContextInspector::new(
            self.control.clone(),
            pool.clone(),
            entry.holding_id.clone(),
            (*self.policy).clone(),
            self.clock.clone(),
            self.holdings.clone(),
        )
    }

    fn proof(&self, headers: &HeaderMap) -> Result<DeviceProof, BusinessError> {
        Ok(parse_inbound_account_request(&self.policy, headers)?.into_proof())
    }

    /// Cookie session proof on the Control pool (`currentSession`):
    /// audience from the request Host, bare `UNAUTHENTICATED` when no
    /// live session matches.
    async fn resolve_session(&self, headers: &HeaderMap) -> Result<AccountSession, BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        let audience = inbound.audience().clone();
        let proof = inbound.into_proof();
        let environment = self.policy.environment.clone();
        let holdings = self.holdings.clone();
        let now = self.now();
        let session = PgUnitOfWork::new(self.control.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    verify_session_in_transaction(
                        &mut *connection,
                        &proof,
                        &audience,
                        &environment,
                        now,
                        &holdings,
                    )
                    .await
                })
            })
            .await
            .map_err(tx_business)?;
        session.ok_or_else(bare_unauthenticated)
    }

    fn is_admin_host(&self, headers: &HeaderMap) -> bool {
        match &self.admin_host {
            Some(admin) => header_text(headers, "host").as_deref() == Some(admin.as_str()),
            None => false,
        }
    }

    /// Platform facts on the Control pool (`requirePlatformContext`
    /// order via the shared manage-authority reader). The
    /// no-assignment case is remapped to the bare encoding.
    async fn platform_facts(
        &self,
        headers: &HeaderMap,
        session: &AccountSession,
    ) -> Result<crate::domain::erpx_manage_authority::PlatformFacts, BusinessError> {
        let is_admin = self.is_admin_host(headers);
        let selected_cookie = cookie_value(headers, "erpx_assignment_platform");
        let user_id = session.user.id.clone();
        let session_id = session.id.clone();
        let now = self.now();
        PgUnitOfWork::new(self.control.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let user_id = user_id.clone();
                let session_id = session_id.clone();
                let cookie = selected_cookie.clone();
                Box::pin(async move {
                    read_platform_facts(
                        &mut *connection,
                        &user_id,
                        &session_id,
                        is_admin,
                        cookie.as_deref(),
                        now,
                    )
                    .await
                    .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => remap_bare_forbidden(error),
                PgTransactionError::Persistence(_) => persistence(),
            })
    }

    async fn holding_identities(&self) -> Result<Vec<HoldingIdentity>, BusinessError> {
        let configured: BTreeSet<String> = self
            .holdings
            .configured()
            .map(|entry| entry.holding_id.as_str().to_owned())
            .collect();
        let pool_slugs: BTreeSet<String> = self.pools.keys().cloned().collect();
        let rows: Vec<(String, String, String)> = PgUnitOfWork::new(self.control.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    let rows: Vec<(String, String, String)> = sqlx::query_as(
                        "SELECT holding_id, slug, display_name FROM holding_bindings WHERE status='active'",
                    )
                    .fetch_all(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                    Ok(rows)
                })
            })
            .await
            .map_err(tx_business)?;
        Ok(rows
            .into_iter()
            .filter(|(id, slug, _)| configured.contains(id) && pool_slugs.contains(slug))
            .map(|(id, slug, display_name)| HoldingIdentity {
                id,
                slug,
                display_name,
            })
            .collect())
    }

    fn choices_reader(&self) -> PgWorkspaceChoices {
        PgWorkspaceChoices::new(
            self.pools
                .iter()
                .map(|(slug, pool)| (slug.clone(), pool.clone()))
                .collect(),
        )
    }
}

/// The gate's long-message FORBIDDEN (TS plain `Error('FORBIDDEN')`
/// after wire mapping) becomes the bare encoding the decision checks.
fn remap_bare_forbidden(error: BusinessError) -> BusinessError {
    if error.kind == FailureKind::Forbidden && error.code == "FORBIDDEN" {
        bare_forbidden()
    } else {
        error
    }
}

fn platform_assignment_value(
    assignment: &crate::domain::erpx_manage_authority::PlatformAssignmentFact,
) -> Value {
    json!({
        "id": assignment.id,
        "role": assignment.role,
        "companyId": Value::Null,
        "branchId": Value::Null,
        "modules": assignment.modules,
        "scopeKind": "platform",
        "scopeNodeId": Value::Null,
    })
}

/// TS `iamJsonList`: jsonb arrays arrive as arrays or JSON text.
fn json_list(value: &Value) -> Result<Vec<String>, BusinessError> {
    let parsed = match value {
        Value::String(text) => serde_json::from_str(text).map_err(|_| unavailable())?,
        other => other.clone(),
    };
    let items = parsed.as_array().ok_or_else(unavailable)?;
    Ok(items
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect())
}

impl PgWorkContextPorts {
    /// TS `canEnterManageErpx`: session/platform identity match, then
    /// any current holding grant on `h003` whose published role holds
    /// the `holding` scope and `manage_erpx.access`.
    async fn can_enter_manage(&self, headers: &HeaderMap) -> Result<bool, BusinessError> {
        let session = self.resolve_session(headers).await?;
        let platform = self.platform_facts(headers, &session).await?;
        if session.user.id != platform.user_id {
            return Ok(false);
        }
        let Some(entry) = self
            .holdings
            .configured()
            .find(|e| e.holding_id.as_str() == "h003")
            .cloned()
        else {
            return Err(unavailable());
        };
        let pool = self.pools.get(&entry.slug).ok_or_else(unavailable)?.clone();
        let user_id = session.user.id.clone();
        let now = self.now();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let user_id = user_id.clone();
                Box::pin(async move {
                    let rows = run_plan(
                        &mut *connection,
                        PC_MANAGE_ERPX_GRANTS,
                        &[
                            Bind::Text(user_id),
                            Bind::Int(now),
                            Bind::Int(now),
                            Bind::Int(now),
                            Bind::Int(now),
                        ],
                        unavailable(),
                    )
                    .await?;
                    let mut grants: Vec<(String, String)> = Vec::with_capacity(rows.len());
                    for row in &rows {
                        grants.push((
                            row.try_get("role").map_err(|_| unavailable())?,
                            row.try_get("company_id").map_err(|_| unavailable())?,
                        ));
                    }
                    let mut companies: Vec<String> =
                        grants.iter().map(|(_, c)| c.clone()).collect();
                    companies.sort();
                    companies.dedup();
                    for company_id in &companies {
                        let ids: Vec<String> = grants
                            .iter()
                            .filter(|(_, c)| c == company_id)
                            .map(|(r, _)| r.clone())
                            .collect();
                        let role_rows = run_plan(
                            &mut *connection,
                            PC_IAM_ROLES_JSON,
                            &[
                                Bind::Text(company_id.clone()),
                                Bind::Text(json!(ids).to_string()),
                            ],
                            unavailable(),
                        )
                        .await?;
                        for role_row in &role_rows {
                            let role: String = role_row.try_get("id").map_err(|_| unavailable())?;
                            let permissions: Value = role_row
                                .try_get("permissions_json")
                                .map_err(|_| unavailable())?;
                            let scopes: Value =
                                role_row.try_get("scopes_json").map_err(|_| unavailable())?;
                            if grants.iter().any(|(r, c)| r == &role && c == company_id)
                                && json_list(&scopes)?.iter().any(|s| s == "holding")
                                && json_list(&permissions)?
                                    .iter()
                                    .any(|p| p == "manage_erpx.access")
                            {
                                return Ok(true);
                            }
                        }
                    }
                    Ok(false)
                })
            })
            .await
            .map_err(tx_business)
    }
}

fn access_assignment_value(choice: &super::account_work_roles::AccountWorkRoleChoice) -> Value {
    let a = choice.assignment();
    json!({
        "id": a.id.as_str(),
        "version": a.version,
        "label": choice.label(),
        "validUntil": a.valid_until,
        "role": a.role,
        "companyId": a.company_id.as_str(),
        "branchId": choice.branch_id().map(|b| b.as_str()),
        "modules": a.modules,
        "scopeKind": a.scope_kind.as_str(),
        "scopeNodeId": a.scope_node_id.as_ref().map(|n| n.as_str()),
    })
}

impl PgWorkContextPorts {
    /// `requireAccountAccess` facts (TS native transport `access`
    /// mode): company hint precedence (front slug → explicit →
    /// request/context headers → company cookie → stored company
    /// preference → single company), structural workspace
    /// resolution, then the current work-role snapshot with empty
    /// grant lists allowed (Inspect).
    async fn access_facts(
        &self,
        headers: &HeaderMap,
        scope: &WorkspaceScope,
        company_id: Option<&str>,
    ) -> Result<AccountAccessFacts, BusinessError> {
        let (slug, branch_slug, department_slug, kind_holding) = match scope {
            WorkspaceScope::Holding { holding_slug } => (holding_slug.clone(), None, None, true),
            WorkspaceScope::Branch {
                holding_slug,
                branch_slug,
            } => (holding_slug.clone(), Some(branch_slug.clone()), None, false),
            WorkspaceScope::Department {
                holding_slug,
                department_slug,
                branch_slug,
            } => (
                holding_slug.clone(),
                branch_slug.clone(),
                Some(department_slug.clone()),
                false,
            ),
            WorkspaceScope::Platform => {
                return Err(BusinessError::invalid(
                    "INTERNAL_ERROR",
                    "The request could not be completed.",
                ));
            }
        };
        let entry = self.holding_entry(&slug)?;
        let host = self.holding_host(&entry.holding_id)?;
        let proof = self.proof(headers)?;
        let inspector = self.inspector(&entry)?;
        let explicit = company_id.filter(|c| !c.is_empty()).map(str::to_owned);
        let front_slug = if kind_holding {
            header_text(headers, "x-erpx-front-company")
        } else {
            None
        };
        let header_company = header_text(headers, "x-erpx-requested-company")
            .or_else(|| header_text(headers, "x-erpx-context-company"));
        let cookie_company = cookie_value(
            headers,
            &format!("erpx_company_{}", entry.holding_id.as_str()),
        );
        let now = self.now();
        let slug_owned = slug.clone();
        inspector
            .with_holding_account_and_control(
                &host,
                proof,
                AccessSources,
                move |c, control, account| {
                    let explicit = explicit.clone();
                    let front_slug = front_slug.clone();
                    let header_company = header_company.clone();
                    let cookie_company = cookie_company.clone();
                    let branch_slug = branch_slug.clone();
                    let department_slug = department_slug.clone();
                    let slug_owned = slug_owned.clone();
                    Box::pin(async move {
                        let mut hint: Option<String> = explicit;
                        let mut legs_done = false;
                        if kind_holding {
                            if let Some(front) = &front_slug {
                                lock_account_company_sources(&mut *c)
                                    .await
                                    .map_err(tx_business)?;
                                let companies =
                                    read_account_companies(&mut *c, account, now)
                                        .await
                                        .map_err(tx_business)?;
                                hint = companies
                                    .iter()
                                    .find(|co| &co.slug == front || &co.id == front)
                                    .map(|co| co.id.clone());
                                legs_done = true;
                            }
                            if !legs_done && hint.is_none() {
                                hint = header_company.or(cookie_company);
                            }
                            if !legs_done && hint.is_none() {
                                hint = sqlx::query_scalar(
                                    "SELECT company_id FROM account_company_preferences WHERE user_id=$1 AND holding_id=$2",
                                )
                                .bind(account.user_id().as_str())
                                .bind(account.holding_id().as_str())
                                .fetch_optional(&mut *control)
                                .await
                                .map_err(|_| unavailable())?;
                            }
                        }
                        if hint.is_none() && kind_holding && front_slug.is_none() {
                            lock_account_company_sources(&mut *c)
                                .await
                                .map_err(tx_business)?;
                            let companies = read_account_companies(&mut *c, account, now)
                                .await
                                .map_err(tx_business)?;
                            if companies.len() == 1 {
                                hint = companies.into_iter().next().map(|co| co.id);
                            }
                        }
                        let mut organization =
                            PgOrganizationReader::new(account.holding_id().clone(), &mut *c);
                        let structural = if front_slug.is_some()
                            || branch_slug.is_some()
                            || department_slug.is_some()
                        {
                            let query = if let Some(front) = &front_slug {
                                WorkspaceRouteQuery::for_company_slug(
                                    branch_slug.clone(),
                                    department_slug.clone(),
                                    front.clone(),
                                )
                            } else if let Some(company) = &hint {
                                WorkspaceRouteQuery::for_company_id(
                                    branch_slug.clone(),
                                    department_slug.clone(),
                                    CompanyId::new(company.clone())
                                        .map_err(|_| unavailable())?,
                                )
                            } else {
                                WorkspaceRouteQuery::new(
                                    branch_slug.clone(),
                                    department_slug.clone(),
                                    None,
                                )
                            }?;
                            resolve_workspace(&mut organization, &query)
                                .await
                                .map_err(tx_business)?
                                .ok_or_else(workspace_not_found)?
                        } else {
                            let company = hint.ok_or_else(company_required)?;
                            let company_id =
                                CompanyId::new(company).map_err(|_| unavailable())?;
                            read_company_context(&mut organization, &company_id)
                                .await
                                .map_err(tx_business)?
                        };
                        let workspace = account.workspace(HoldingWorkspaceRequest {
                            company_id: structural.company().company_id.clone(),
                            branch_slug: structural.branch().map(|n| n.slug.clone()),
                            department_slug: structural.department().map(|n| n.slug.clone()),
                            expected: None,
                            mutation: false,
                        });
                        let facts =
                            read_account_work_roles(&mut *c, &workspace, now, true)
                                .await
                                .map_err(tx_business)?;
                        facts.require_current(&mut *c, &workspace, now)
                            .await
                            .map_err(tx_business)?;
                        let request = workspace.request();
                        Ok(AccountAccessFacts {
                            session_id: request.session_id.as_str().to_owned(),
                            user_id: request.user_id.as_str().to_owned(),
                            expires_at: request.session_expires_at,
                            scope: resolved_scope(
                                facts.workspace(),
                                request.holding_id.as_str(),
                                &slug_owned,
                            ),
                            assignments: facts.choices().map(access_assignment_value).collect(),
                        })
                    })
                },
            )
            .await
            .map_err(tx_business)
    }
}

fn resolved_scope(
    lineage: &WorkspaceLineageFact,
    holding_id: &str,
    requested_slug: &str,
) -> ResolvedScope {
    if let Some(department_id) = &lineage.department_id {
        ResolvedScope::Department {
            holding_id: holding_id.to_owned(),
            holding_slug: requested_slug.to_owned(),
            company_id: lineage.company_id.as_str().to_owned(),
            branch_id: lineage.branch_id.as_ref().map(|b| b.as_str().to_owned()),
            department_id: department_id.as_str().to_owned(),
        }
    } else if let Some(branch_id) = &lineage.branch_id {
        ResolvedScope::Branch {
            holding_id: holding_id.to_owned(),
            holding_slug: requested_slug.to_owned(),
            company_id: lineage.company_id.as_str().to_owned(),
            branch_id: branch_id.as_str().to_owned(),
        }
    } else {
        ResolvedScope::Holding {
            holding_id: holding_id.to_owned(),
            holding_slug: requested_slug.to_owned(),
            company_id: lineage.company_id.as_str().to_owned(),
        }
    }
}

// ---------------------------------------------------------------------------
// Local work-role preference store + initialization policy.
//
// Byte-identical ports of the work-projection owners
// (`identity_selection_preferences` adapter, `work_role_store`
// application/domain). Duplicated only because identity-access
// cannot depend on work-projection (it depends on identity-access);
// extraction is a lead follow-up named in the lane report.
// ---------------------------------------------------------------------------

const MAX_SAFE: i64 = 9_007_199_254_740_991;
type PreferenceUnit = (String, i32, String, String);
type PreferenceImage = Option<(String, i64, i64)>;

fn preference_changed() -> PgTransactionError<BusinessError> {
    changed().into()
}

async fn preference_unit(
    c: &mut PgConnection,
) -> Result<PreferenceUnit, PgTransactionError<BusinessError>> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("WORK_PREFERENCE_UNIT_REQUIRED").into());
    }
    Ok(sqlx::query_as(
        "SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text",
    )
    .fetch_one(c)
    .await?)
}

async fn preference_image(
    c: &mut PgConnection,
    user: &UserId,
    company: &CompanyId,
) -> Result<PreferenceImage, PgTransactionError<BusinessError>> {
    Ok(sqlx::query_as(
        "SELECT assignment_id,assignment_version,updated_at FROM work_role_preferences WHERE user_id=$1 AND company_id=$2 FOR SHARE",
    )
    .bind(user.as_str())
    .bind(company.as_str())
    .fetch_optional(c)
    .await?)
}

async fn lock_local_work_role_preferences(
    c: &mut PgConnection,
) -> Result<(), PgTransactionError<BusinessError>> {
    if !c.is_in_transaction() {
        return Err(preference_changed());
    }
    sqlx::query("LOCK TABLE work_role_preferences IN SHARE ROW EXCLUSIVE MODE")
        .execute(c)
        .await?;
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RoleReference {
    id: AssignmentId,
    version: i64,
}

struct LocalWorkRolePreference {
    unit: PreferenceUnit,
    user: UserId,
    company: CompanyId,
    image: PreferenceImage,
}

impl LocalWorkRolePreference {
    fn reference(&self) -> Option<RoleReference> {
        let (id, version, _) = self.image.as_ref()?;
        if !(1..=MAX_SAFE).contains(version) {
            return None;
        }
        Some(RoleReference {
            id: AssignmentId::new(id.clone()).ok()?,
            version: *version,
        })
    }

    async fn require_current(
        &self,
        c: &mut PgConnection,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        if preference_unit(c).await? != self.unit
            || preference_image(c, &self.user, &self.company).await? != self.image
        {
            return Err(preference_changed());
        }
        Ok(())
    }

    async fn remember(
        self,
        c: &mut PgConnection,
        assignment: &RoleReference,
        now: i64,
    ) -> Result<Self, PgTransactionError<BusinessError>> {
        self.require_current(c).await?;
        if !(1..=MAX_SAFE).contains(&assignment.version) || !(0..=MAX_SAFE).contains(&now) {
            return Err(preference_changed());
        }
        sqlx::query("INSERT INTO work_role_preferences(user_id,company_id,assignment_id,assignment_version,updated_at)VALUES($1,$2,$3,$4,$5)ON CONFLICT(user_id,company_id)DO UPDATE SET assignment_id=excluded.assignment_id,assignment_version=excluded.assignment_version,updated_at=excluded.updated_at")
            .bind(self.user.as_str())
            .bind(self.company.as_str())
            .bind(assignment.id.as_str())
            .bind(assignment.version)
            .bind(now)
            .execute(&mut *c)
            .await?;
        let saved = Self {
            image: Some((assignment.id.as_str().into(), assignment.version, now)),
            ..self
        };
        saved.require_current(c).await?;
        Ok(saved)
    }
}

async fn read_local_work_role_preference(
    c: &mut PgConnection,
    user: &UserId,
    company: &CompanyId,
) -> Result<LocalWorkRolePreference, PgTransactionError<BusinessError>> {
    Ok(LocalWorkRolePreference {
        unit: preference_unit(c).await?,
        user: user.clone(),
        company: company.clone(),
        image: preference_image(c, user, company).await?,
    })
}

enum InitialRole {
    Preserve,
    Unselected,
    Select {
        assignment: RoleReference,
        restoring: bool,
    },
}

/// `initial_work_role` for the `InitializeWorkspace` purpose.
fn initial_role(
    has_current_row: bool,
    preference: Option<&RoleReference>,
    assignments: &[RoleReference],
    eligible: &[RoleReference],
) -> InitialRole {
    if has_current_row {
        return InitialRole::Preserve;
    }
    if let Some(found) = preference.and_then(|p| assignments.iter().find(|a| **a == *p)) {
        return InitialRole::Select {
            assignment: found.clone(),
            restoring: true,
        };
    }
    if assignments.len() == 1 && eligible.len() == 1 && assignments[0] == eligible[0] {
        return InitialRole::Select {
            assignment: eligible[0].clone(),
            restoring: false,
        };
    }
    InitialRole::Unselected
}

fn selection_identity_matches(
    session_id: &str,
    user_id: &str,
    company_id: &str,
    holding_id: &str,
    request: &WorkContextRequest,
) -> bool {
    session_id == request.session_id.as_str()
        && user_id == request.user_id.as_str()
        && company_id == request.company_id.as_str()
        && holding_id == request.holding_id.as_str()
}

/// Selection source fences (composition `RoleSources`): work roles,
/// local preference store, workflow audit sources.
#[derive(Clone)]
struct SelectionSources;

impl HoldingWorkSourcePreparation for SelectionSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_account_work_roles(&mut *connection, true).await?;
            lock_local_work_role_preferences(&mut *connection).await?;
            lock_work_role_audit_sources(&mut *connection).await?;
            Ok(())
        })
    }
}

struct AuditSource<'a> {
    selection: &'a RetainedAccountWorkSelection,
    scope: &'a HoldingAccountWorkScope,
    now: i64,
    facts: WorkRoleSelectionAudit,
}

impl PgWorkRoleSelectionAuditSource for AuditSource<'_> {
    fn facts(&self) -> &WorkRoleSelectionAudit {
        &self.facts
    }

    async fn require_current(
        &self,
        c: &mut PgConnection,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        self.selection
            .require_current(c, self.scope, self.now)
            .await
    }
}

fn domain_selection(
    selection: &super::account_work_roles::AccountWorkSelection,
) -> ActiveSelection {
    ActiveSelection {
        assignment_id: selection.assignment_id.clone(),
        assignment_version: selection.assignment_version,
        revision: selection.revision,
        expires_at: selection.expires_at,
    }
}

impl PgWorkContextPorts {
    /// `initializeWorkSelection` semantics (composition
    /// `WorkRoleAction::Initialize`): re-read current facts on the
    /// Holding write unit, preserve any current row, restore the
    /// saved preference, else initialize an unambiguous single
    /// eligible grant — remembering the preference and writing the
    /// `work.role.select` audit (Workflow owner) on change.
    async fn selection_facts(
        &self,
        headers: &HeaderMap,
        input: &SelectionInput,
    ) -> Result<Option<ActiveSelection>, BusinessError> {
        let entry = self.holding_entry(&input.holding_slug)?;
        if entry.holding_id.as_str() != input.holding_id {
            return Err(workspace_unavailable());
        }
        let host = self.holding_host(&entry.holding_id)?;
        let proof = self.proof(headers)?;
        let inspector = self.inspector(&entry)?;
        let company_id = CompanyId::new(input.company_id.clone()).map_err(|_| unavailable())?;
        let input_session = input.session_id.clone();
        let input_user = input.user_id.clone();
        let input_company = input.company_id.clone();
        let input_holding = input.holding_id.clone();
        let now = self.now();
        inspector
            .with_account_work(
                &host,
                proof,
                HoldingWorkspaceRequest {
                    company_id,
                    branch_slug: input.branch_slug.clone(),
                    department_slug: input.department_slug.clone(),
                    expected: None,
                    mutation: false,
                },
                SelectionSources,
                move |c, scope| {
                    let input_session = input_session.clone();
                    let input_user = input_user.clone();
                    let input_company = input_company.clone();
                    let input_holding = input_holding.clone();
                    Box::pin(async move {
                        if !selection_identity_matches(
                            &input_session,
                            &input_user,
                            &input_company,
                            &input_holding,
                            scope.request(),
                        ) {
                            return Err(changed().into());
                        }
                        let before = read_account_work_roles(&mut *c, scope, now, false)
                            .await
                            .map_err(tx_business)?;
                        let request = scope.request();
                        let preference = read_local_work_role_preference(
                            &mut *c,
                            &request.user_id,
                            &request.company_id,
                        )
                        .await
                        .map_err(tx_business)?;
                        let refs: Vec<RoleReference> = before
                            .choices()
                            .map(|choice| {
                                let a = choice.assignment();
                                RoleReference {
                                    id: a.id.clone(),
                                    version: a.version,
                                }
                            })
                            .collect();
                        let eligible: Vec<RoleReference> = before
                            .eligible()
                            .map(|choice| {
                                let a = choice.assignment();
                                RoleReference {
                                    id: a.id.clone(),
                                    version: a.version,
                                }
                            })
                            .collect();
                        let saved_ref = preference.reference();
                        let plan = initial_role(
                            before.selection().is_some(),
                            saved_ref.as_ref(),
                            &refs,
                            &eligible,
                        );
                        let InitialRole::Select {
                            assignment,
                            restoring,
                        } = plan
                        else {
                            before
                                .require_current(&mut *c, scope, now)
                                .await
                                .map_err(tx_business)?;
                            preference
                                .require_current(&mut *c)
                                .await
                                .map_err(tx_business)?;
                            return Ok(before.selection().map(domain_selection));
                        };
                        let selected = if restoring {
                            before
                                .select_restoring(
                                    &mut *c,
                                    scope,
                                    &assignment.id,
                                    assignment.version,
                                    0,
                                    now,
                                )
                                .await
                        } else {
                            before
                                .select(&mut *c, scope, &assignment.id, assignment.version, 0, now)
                                .await
                        }
                        .map_err(tx_business)?;
                        let saved = if selected.changed() && !restoring {
                            preference
                                .remember(&mut *c, &assignment, now)
                                .await
                                .map_err(tx_business)?
                        } else {
                            preference
                        };
                        let audit = if selected.changed() {
                            let facts = WorkRoleSelectionAudit {
                                id: uuid::Uuid::new_v4().to_string(),
                                command_id: uuid::Uuid::new_v4().to_string(),
                                user_id: request.user_id.as_str().to_owned(),
                                assignment_id: assignment.id.as_str().to_owned(),
                                company_id: request.company_id.as_str().to_owned(),
                                revision: selected
                                    .current()
                                    .selection()
                                    .ok_or_else(changed)?
                                    .revision,
                                restoring,
                                created_at: now,
                                authority: selected.audit_authority(),
                            };
                            Some(
                                write_work_role_selection_audit(
                                    &mut *c,
                                    &AuditSource {
                                        selection: &selected,
                                        scope,
                                        now,
                                        facts,
                                    },
                                )
                                .await
                                .map_err(tx_business)?,
                            )
                        } else {
                            None
                        };
                        sqlx::raw_sql("SET CONSTRAINTS ALL IMMEDIATE")
                            .execute(&mut *c)
                            .await
                            .map_err(|_| unavailable())?;
                        selected
                            .require_current(&mut *c, scope, now)
                            .await
                            .map_err(tx_business)?;
                        saved.require_current(&mut *c).await.map_err(tx_business)?;
                        if let Some(retained) = audit {
                            retained
                                .require_current(&mut *c)
                                .await
                                .map_err(tx_business)?;
                        }
                        Ok(selected.current().selection().map(domain_selection))
                    })
                },
            )
            .await
            .map_err(tx_business)
    }
}

impl WorkContextPorts for PgWorkContextPorts {
    fn session<'a>(&'a self, headers: &'a HeaderMap) -> WorkContextFuture<'a, SessionUser> {
        Box::pin(async move {
            let session = self.resolve_session(headers).await?;
            Ok(SessionUser {
                id: session.user.id,
                name: session.user.name,
                email: session.user.email,
            })
        })
    }

    fn choices<'a>(&'a self, headers: &'a HeaderMap) -> WorkContextFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let session = self.resolve_session(headers).await?;
            let identities = self.holding_identities().await?;
            let now = self.now();
            self.choices_reader()
                .all(&identities, &session.user.id, now)
                .await
        })
    }

    fn manage<'a>(&'a self, headers: &'a HeaderMap) -> WorkContextFuture<'a, bool> {
        Box::pin(async move { self.can_enter_manage(headers).await })
    }

    fn platform<'a>(&'a self, headers: &'a HeaderMap) -> WorkContextFuture<'a, PlatformFacts> {
        Box::pin(async move {
            let session = self.resolve_session(headers).await?;
            let facts = self.platform_facts(headers, &session).await?;
            Ok(PlatformFacts {
                user_id: facts.user_id,
                assignment_id: facts.assignment_id,
                assignments: facts
                    .assignments
                    .iter()
                    .map(platform_assignment_value)
                    .collect(),
            })
        })
    }

    fn access<'a>(
        &'a self,
        headers: &'a HeaderMap,
        scope: &'a WorkspaceScope,
        company_id: Option<&'a str>,
    ) -> WorkContextFuture<'a, AccountAccessFacts> {
        Box::pin(async move { self.access_facts(headers, scope, company_id).await })
    }

    fn selection<'a>(
        &'a self,
        headers: &'a HeaderMap,
        input: &'a SelectionInput,
        _assignments: &'a [Value],
        _eligible: &'a [Value],
    ) -> WorkContextFuture<'a, Option<ActiveSelection>> {
        Box::pin(async move { self.selection_facts(headers, input).await })
    }

    fn assignment_choices<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_id: &'a str,
        assignment_id: &'a str,
    ) -> WorkContextFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let session = self.resolve_session(headers).await?;
            let identities = self.holding_identities().await?;
            let now = self.now();
            self.choices_reader()
                .for_assignment(
                    &identities,
                    holding_id,
                    &session.user.id,
                    assignment_id,
                    now,
                )
                .await
        })
    }
}

/// Byte-identical to the retired `holdingBindingBySlug` statement
/// (same literal as `account_join_postgres::SQL_HOLDING_BY_SLUG`).
const SQL_HOLDING_BY_SLUG: &str =
    "SELECT holding_id, slug, display_name FROM holding_bindings WHERE slug=$1 AND status='active'";

impl WorkContextHoldingBinding for PgWorkContextPorts {
    fn holding_id_by_slug<'a>(&'a self, slug: &'a str) -> HoldingBindingFuture<'a> {
        Box::pin(async move {
            let slug = slug.to_owned();
            let rows: Vec<(String, String, String)> = PgUnitOfWork::new(self.control.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let slug = slug.clone();
                    Box::pin(async move {
                        let rows: Vec<(String, String, String)> =
                            sqlx::query_as(SQL_HOLDING_BY_SLUG)
                                .bind(&slug)
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                        Ok(rows)
                    })
                })
                .await
                .map_err(tx_business)?;
            rows.into_iter()
                .next()
                .map(|(id, _, _)| id)
                .ok_or_else(bare_holding_not_found)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;
    use erpx_platform_shared_server::public::RecordId;

    fn headers_with_cookie(cookie: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("cookie", HeaderValue::from_str(cookie).unwrap());
        headers
    }

    #[test]
    fn cookie_value_decodes_first_match_and_rejects_malformed() {
        let headers = headers_with_cookie(
            "other=1; erpx_assignment_platform=pa%202; erpx_assignment_platform=second",
        );
        assert_eq!(
            cookie_value(&headers, "erpx_assignment_platform").as_deref(),
            Some("pa 2")
        );
        let bad = headers_with_cookie("erpx_assignment_platform=%E0%A4%A");
        assert_eq!(cookie_value(&bad, "erpx_assignment_platform"), None);
        let absent = headers_with_cookie("other=1");
        assert_eq!(cookie_value(&absent, "erpx_assignment_platform"), None);
        assert_eq!(decode_uri_component("a+b%2Bc").as_deref(), Some("a+b+c"));
    }

    #[test]
    fn bare_encodings_match_ts_throws() {
        let unauthenticated = bare_unauthenticated();
        assert_eq!(unauthenticated.kind, FailureKind::Unauthenticated);
        assert_eq!(unauthenticated.code, "UNAUTHENTICATED");
        assert_eq!(unauthenticated.message, "UNAUTHENTICATED");
        let forbidden = bare_forbidden();
        assert_eq!(forbidden.kind, FailureKind::Forbidden);
        assert_eq!(forbidden.code, "FORBIDDEN");
        assert_eq!(forbidden.message, "FORBIDDEN");
        let holding = bare_holding_not_found();
        assert_eq!(holding.code, "HOLDING_NOT_FOUND");
        assert_eq!(holding.message, "HOLDING_NOT_FOUND");
    }

    #[test]
    fn platform_forbidden_remaps_only_the_bare_case() {
        let gate = crate::domain::erpx_manage_authority::platform_assignment_forbidden();
        let remapped = remap_bare_forbidden(gate);
        assert_eq!(remapped.code, "FORBIDDEN");
        assert_eq!(remapped.message, "FORBIDDEN");
        let other = BusinessError::new(FailureKind::Forbidden, "MANAGE_ERPX_FORBIDDEN", "Nope.");
        assert_eq!(remap_bare_forbidden(other).code, "MANAGE_ERPX_FORBIDDEN");
    }

    #[test]
    fn platform_assignment_wire_matches_ts_context() {
        let value = platform_assignment_value(
            &crate::domain::erpx_manage_authority::PlatformAssignmentFact {
                id: "pa1".into(),
                role: "platform_admin".into(),
                modules: vec!["iam".into()],
            },
        );
        assert_eq!(
            value,
            json!({
                "id": "pa1",
                "role": "platform_admin",
                "companyId": Value::Null,
                "branchId": Value::Null,
                "modules": ["iam"],
                "scopeKind": "platform",
                "scopeNodeId": Value::Null,
            })
        );
    }

    #[test]
    fn json_list_accepts_arrays_and_json_text() {
        assert_eq!(json_list(&json!(["holding"])).unwrap(), ["holding"]);
        assert_eq!(
            json_list(&Value::String("[\"holding\",\"branch\"]".into())).unwrap(),
            ["holding", "branch"]
        );
        assert!(json_list(&json!({"a": 1})).is_err());
    }

    #[test]
    fn resolved_scope_uses_lineage_ids() {
        let lineage = WorkspaceLineageFact {
            company_id: CompanyId::new("c1").unwrap(),
            branch_id: Some(RecordId::new("b1").unwrap()),
            department_id: Some(RecordId::new("d1").unwrap()),
            branch_slug: None,
            department_slug: None,
        };
        assert_eq!(
            resolved_scope(&lineage, "h001", "acme"),
            ResolvedScope::Department {
                holding_id: "h001".into(),
                holding_slug: "acme".into(),
                company_id: "c1".into(),
                branch_id: Some("b1".into()),
                department_id: "d1".into(),
            }
        );
        let holding = WorkspaceLineageFact {
            branch_id: None,
            department_id: None,
            ..lineage
        };
        assert_eq!(
            resolved_scope(&holding, "h001", "acme"),
            ResolvedScope::Holding {
                holding_id: "h001".into(),
                holding_slug: "acme".into(),
                company_id: "c1".into(),
            }
        );
    }

    fn reference(id: &str, version: i64) -> RoleReference {
        RoleReference {
            id: AssignmentId::new(id).unwrap(),
            version,
        }
    }

    #[test]
    fn initial_role_preserves_restores_and_initializes() {
        let a = reference("a1", 1);
        let b = reference("a2", 1);
        // Existing row always preserved.
        assert!(matches!(
            initial_role(true, None, &[a.clone()], &[a.clone()]),
            InitialRole::Preserve
        ));
        // Saved preference restores when still assigned (any eligible subset).
        match initial_role(false, Some(&a), &[a.clone(), b.clone()], &[b.clone()]) {
            InitialRole::Select {
                assignment,
                restoring,
            } => {
                assert_eq!(assignment, a);
                assert!(restoring);
            }
            _ => panic!("expected restore select"),
        }
        // Unambiguous single eligible grant initializes without restore.
        match initial_role(false, None, &[a.clone()], &[a.clone()]) {
            InitialRole::Select {
                assignment,
                restoring,
            } => {
                assert_eq!(assignment.id.as_str(), "a1");
                assert!(!restoring);
            }
            _ => panic!("expected initialize select"),
        }
        // Ambiguous grants stay unselected.
        assert!(matches!(
            initial_role(false, None, &[a.clone(), b.clone()], &[a.clone(), b]),
            InitialRole::Unselected
        ));
        // Preference for a removed grant never switches implicitly.
        assert!(matches!(
            initial_role(
                false,
                Some(&reference("gone", 1)),
                &[a.clone()],
                &[a.clone()]
            ),
            InitialRole::Select {
                restoring: false,
                ..
            }
        ));
    }

    #[test]
    fn saved_preference_outside_eligible_workspace_restores_only_when_still_assigned() {
        let saved = reference("saved", 1);
        let other = reference("other", 1);
        match initial_role(false, Some(&saved), &[saved.clone()], &[]) {
            InitialRole::Select {
                assignment,
                restoring,
            } => {
                assert_eq!(assignment, saved);
                assert!(restoring);
            }
            _ => panic!("expected saved-choice restore outside eligible workspace"),
        }
        assert!(matches!(
            initial_role(
                false,
                Some(&reference("revoked", 1)),
                &[saved.clone(), other.clone()],
                &[saved.clone(), other],
            ),
            InitialRole::Unselected
        ));
        match initial_role(false, Some(&reference("saved", 2)), &[saved.clone()], &[saved]) {
            InitialRole::Select {
                assignment,
                restoring,
            } => {
                assert_eq!(assignment, reference("saved", 1));
                assert!(!restoring);
            }
            _ => panic!("expected eligible initialization for stale saved version"),
        }
    }

    fn work_request(
        holding_id: &str,
        company_id: &str,
        session_id: &str,
        user_id: &str,
    ) -> WorkContextRequest {
        WorkContextRequest {
            holding_id: HoldingId::new(holding_id).unwrap(),
            company_id: CompanyId::new(company_id).unwrap(),
            branch_slug: None,
            department_slug: None,
            session_id: RecordId::new(session_id).unwrap(),
            user_id: UserId::new(user_id).unwrap(),
            session_expires_at: 1,
            expected: None,
            mutation: false,
        }
    }

    #[test]
    fn selection_identity_binds_access_facts_to_verified_request() {
        let request = work_request("h001", "c1", "s1", "u1");
        assert!(selection_identity_matches("s1", "u1", "c1", "h001", &request));
        assert!(!selection_identity_matches("s2", "u1", "c1", "h001", &request));
        assert!(!selection_identity_matches("s1", "u2", "c1", "h001", &request));
        assert!(!selection_identity_matches("s1", "u1", "c2", "h001", &request));
        assert!(!selection_identity_matches("s1", "u1", "c1", "h002", &request));
        assert!(!selection_identity_matches("", "", "", "", &request));
    }
}
