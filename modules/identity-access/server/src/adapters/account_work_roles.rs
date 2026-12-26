//! Current account-only role choices and selected-session writes. The verified
//! Holding account scope is mandatory; these facts grant no business permission.
use super::holding_work_context::HoldingAccountWorkScope;
use crate::domain::work_context::{
    WorkAssignmentFact, WorkScopeKind, WorkspaceLineageFact, assignment_applies,
};
use erpx_organization_server::public::{
    CompanyContext, NodeKind, OrganizationNode, PgOrganizationReader, WorkspaceRouteQuery,
    lock_hierarchy_sources, read_company_context, resolve_workspace,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, FailureKind, RecordId, UserId,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your access or work role changed. Review and choose again.",
    )
    .into()
}
fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_ACCESS_UNAVAILABLE",
        "Unable to read current account access.",
    )
    .into()
}
/// JavaScript safe-integer ceiling of the retained TS work-role transport
/// (`Number.isSafeInteger`); larger JSON numbers cannot round-trip.
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
/// Retained TS transport `text()` bound: non-empty, at most 8192 UTF-8 bytes.
const MAX_ASSIGNMENT_ID_BYTES: usize = 8192;
fn parse_work_selection(
    s: &Value,
    user_id: &str,
    session_id: &str,
    company_id: &str,
) -> Result<AccountWorkSelection, Error> {
    if s["user_id"] != user_id || s["session_id"] != session_id || s["company_id"] != company_id {
        return Err(changed());
    }
    let optional_string = |key: &str| -> Result<Option<String>, Error> {
        if s[key].is_null() {
            Ok(None)
        } else {
            s[key]
                .as_str()
                .filter(|v| !v.is_empty() && v.len() <= MAX_ASSIGNMENT_ID_BYTES)
                .map(|v| Some(v.into()))
                .ok_or_else(changed)
        }
    };
    let optional_number = |key: &str| -> Result<Option<i64>, Error> {
        if s[key].is_null() {
            Ok(None)
        } else {
            s[key]
                .as_i64()
                .filter(|v| *v >= 1 && *v <= MAX_SAFE_INTEGER)
                .map(Some)
                .ok_or_else(changed)
        }
    };
    Ok(AccountWorkSelection {
        assignment_id: optional_string("assignment_id")?,
        assignment_version: optional_number("assignment_version")?,
        revision: s["revision"]
            .as_i64()
            .filter(|v| *v >= 0 && *v <= MAX_SAFE_INTEGER)
            .ok_or_else(changed)?,
        // The retained TS transport requires a safe integer of at least 1.
        expires_at: s["expires_at"]
            .as_i64()
            .filter(|v| *v >= 1 && *v <= MAX_SAFE_INTEGER)
            .ok_or_else(changed)?,
    })
}
fn work_scope_kind(kind: &str) -> Result<WorkScopeKind, Error> {
    match kind {
        "holding" => Ok(WorkScopeKind::Holding),
        "branch" => Ok(WorkScopeKind::Branch),
        "department" => Ok(WorkScopeKind::Department),
        _ => Err(unavailable()),
    }
}
fn role_matches_assignment(role: &Role, assignment: &Assignment) -> bool {
    role.id == assignment.role
        && role.status == "active"
        && (role.company_id == "*" || role.company_id == assignment.company_id)
}
fn role_usable_at_scope(role: &Role, scope_kind: &str) -> bool {
    role.published_revision >= 1 && role.scopes.iter().any(|s| s == scope_kind)
}
fn choice_label(
    role_name: &str,
    company_name: &str,
    branch_name: Option<&str>,
    department_name: Option<&str>,
) -> String {
    let mut label = vec![role_name, company_name];
    if let Some(branch) = branch_name {
        label.push(branch);
    }
    if let Some(department) = department_name {
        label.push(department);
    }
    label.join(" · ")
}
fn retained_selection(
    selection: Option<&AccountWorkSelection>,
    id: &AssignmentId,
    version: i64,
    revision: i64,
    now: i64,
) -> bool {
    selection.is_some_and(|s| {
        s.assignment_id.as_deref() == Some(id.as_str())
            && s.assignment_version == Some(version)
            && s.revision == revision
            && s.expires_at > now
    })
}
fn holding_workspace_choice(company_id: &str) -> AccountWorkspaceChoice {
    AccountWorkspaceChoice {
        kind: "holding",
        id: company_id.into(),
        label: "Holding".into(),
        branch_slug: None,
        department_slug: None,
        inherited: false,
    }
}
fn exact_choice(
    choices: &[AccountWorkRoleChoice],
    kind: WorkScopeKind,
    node_id: &RecordId,
) -> bool {
    choices.iter().any(|g| {
        g.assignment.scope_kind == kind && g.assignment.scope_node_id.as_ref() == Some(node_id)
    })
}
fn selectable_choice<'a>(
    roles: &'a CurrentAccountWorkRoles,
    id: &AssignmentId,
    version: i64,
) -> Option<&'a AccountWorkRoleChoice> {
    roles
        .eligible()
        .find(|a| &a.assignment.id == id && a.assignment.version == version)
}
fn saved_choice<'a>(
    roles: &'a CurrentAccountWorkRoles,
    id: &AssignmentId,
    version: i64,
) -> Option<&'a AccountWorkRoleChoice> {
    roles
        .choices()
        .find(|a| &a.assignment.id == id && a.assignment.version == version)
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct HierarchyImage(
    OrganizationNode,
    Option<OrganizationNode>,
    Option<OrganizationNode>,
);
fn hierarchy(c: &CompanyContext) -> HierarchyImage {
    HierarchyImage(
        c.company().clone(),
        c.branch().cloned(),
        c.department().cloned(),
    )
}
#[derive(Clone, Deserialize)]
struct Assignment {
    id: String,
    user_id: String,
    company_id: String,
    role: String,
    modules_json: String,
    scope_kind: String,
    scope_node_id: Option<String>,
    version: i64,
    valid_from: i64,
    valid_until: i64,
    revoked_at: Option<i64>,
}
#[derive(Clone, Deserialize)]
struct Role {
    id: String,
    company_id: String,
    name: String,
    published_revision: i64,
    status: String,
    scopes: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct AccountWorkSelection {
    pub assignment_id: Option<String>,
    #[cfg_attr(feature = "contracts", ts(type = "number | null"))]
    pub assignment_version: Option<i64>,
    #[cfg_attr(feature = "contracts", ts(type = "number"))]
    pub revision: i64,
    #[cfg_attr(feature = "contracts", ts(type = "number"))]
    pub expires_at: i64,
}
#[derive(Clone, Debug)]
pub struct AccountWorkRoleChoice {
    assignment: WorkAssignmentFact,
    label: String,
    branch_id: Option<RecordId>,
    branch_slug: Option<String>,
    department_slug: Option<String>,
}
impl AccountWorkRoleChoice {
    pub fn branch_id(&self) -> Option<&RecordId> {
        self.branch_id.as_ref()
    }
    pub fn branch_slug(&self) -> Option<&str> {
        self.branch_slug.as_deref()
    }
    pub fn department_slug(&self) -> Option<&str> {
        self.department_slug.as_deref()
    }
    pub fn assignment(&self) -> &WorkAssignmentFact {
        &self.assignment
    }
    pub fn label(&self) -> &str {
        &self.label
    }
}
#[derive(Clone)]
struct Image {
    iam: Value,
    organization: Vec<HierarchyImage>,
    selection: Option<Value>,
}
impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        self.iam == other.iam
            && self.organization == other.organization
            && self.selection == other.selection
    }
}
impl Eq for Image {}
struct Captured {
    image: Image,
    choices: Vec<AccountWorkRoleChoice>,
    workspace: WorkspaceLineageFact,
    selection: Option<AccountWorkSelection>,
    user_id: UserId,
}
/// Write intent precedes the first Holding snapshot. Exclusive context ordering
/// also waits for a legacy role selector before taking preference/audit locks.
pub async fn lock_account_work_roles(c: &mut PgConnection, write: bool) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(changed());
    }
    if write {
        sqlx::query("LOCK TABLE active_work_contexts IN EXCLUSIVE MODE")
            .execute(&mut *c)
            .await?;
    } else {
        sqlx::query("LOCK TABLE active_work_contexts IN SHARE MODE")
            .execute(&mut *c)
            .await?;
    }
    sqlx::query("LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,iam_revoked_sessions,iam_access_subjects,iam_access_invitations IN SHARE MODE").execute(&mut *c).await?;
    lock_hierarchy_sources(c).await
}
async fn capture(
    allow_empty: bool,
    c: &mut PgConnection,
    scope: &HoldingAccountWorkScope,
    now: i64,
) -> Result<Captured, Error> {
    scope.require_current(c, now).await?;
    let r = scope.request();
    let gate=sqlx::query("SELECT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=$1 AND user_id=$2 AND company_id=$3) revoked,iam_principal_active($2,$3,$4) principal_active,EXISTS(SELECT 1 FROM iam_members m JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id WHERE m.user_id=$2 AND m.company_id=$3 AND m.status='active' AND m.login_policy='directory' AND c.status='active' AND i.observed_at<=$4-300000) directory_stale").bind(r.session_id.as_str()).bind(r.user_id.as_str()).bind(r.company_id.as_str()).bind(now).fetch_one(&mut *c).await?;
    if gate.try_get::<bool, _>("revoked")? {
        return Err(BusinessError::new(
            FailureKind::Unauthenticated,
            "SESSION_REVOKED",
            "Sign in again to access this company.",
        )
        .into());
    }
    if gate.try_get::<bool, _>("directory_stale")? {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "DIRECTORY_ACCESS_UNAVAILABLE",
            "Your directory access needs a successful refresh.",
        )
        .into());
    }
    if !gate.try_get::<bool, _>("principal_active")? {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ACCOUNT_ACCESS_UNAVAILABLE",
            "The Company account is unavailable.",
        )
        .into());
    }
    let rows=sqlx::query("SELECT CASE WHEN octet_length(to_jsonb(a)::text)<=32768 THEN to_jsonb(a) END image,iam_assignment_active(a.id,$3) AND a.revoked_at IS NULL AND a.valid_from<=$3 AND a.valid_until>$3 active FROM assignments a WHERE a.user_id=$1 AND a.company_id=$2 ORDER BY a.id LIMIT 1001 FOR SHARE OF a").bind(r.user_id.as_str()).bind(r.company_id.as_str()).bind(now).fetch_all(&mut *c).await?;
    if rows.len() > 1000 {
        return Err(unavailable());
    }
    let roles:Vec<Option<Value>>=sqlx::query_scalar("SELECT CASE WHEN octet_length(jsonb_build_object('id',role.id,'company_id',role.company_id,'name',role.name,'published_revision',role.published_revision,'status',role.status,'scopes',revision.scopes_json)::text)<=8192 THEN jsonb_build_object('id',role.id,'company_id',role.company_id,'name',role.name,'published_revision',role.published_revision,'status',role.status,'scopes',revision.scopes_json) END FROM iam_roles role JOIN iam_role_revisions revision ON revision.company_id=role.company_id AND revision.role_id=role.id AND revision.revision=role.published_revision WHERE role.company_id IN('*',$1) AND role.id IN(SELECT role FROM assignments WHERE user_id=$2 AND company_id=$1) ORDER BY role.company_id,role.id LIMIT 1001 FOR SHARE OF role,revision").bind(r.company_id.as_str()).bind(r.user_id.as_str()).fetch_all(&mut *c).await?;
    if roles.len() > 1000 || roles.iter().any(Option::is_none) {
        return Err(unavailable());
    }
    let roles = roles
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(unavailable)?;
    let definitions = roles
        .iter()
        .cloned()
        .map(serde_json::from_value::<Role>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| unavailable())?;
    let selection:Option<Value>=sqlx::query_scalar("SELECT to_jsonb(s) FROM active_work_contexts s WHERE session_id=$1 AND company_id=$2 FOR SHARE OF s").bind(r.session_id.as_str()).bind(r.company_id.as_str()).fetch_optional(&mut *c).await?;
    let selected = selection
        .as_ref()
        .map(|s| {
            parse_work_selection(
                s,
                r.user_id.as_str(),
                r.session_id.as_str(),
                r.company_id.as_str(),
            )
        })
        .transpose()?;
    let mut organization = PgOrganizationReader::new(r.holding_id.clone(), &mut *c);
    let company = read_company_context(&mut organization, &r.company_id).await?;
    let requested = if r.branch_slug.is_none() && r.department_slug.is_none() {
        company.clone()
    } else {
        resolve_workspace(
            &mut organization,
            &WorkspaceRouteQuery::for_company_id(
                r.branch_slug.clone(),
                r.department_slug.clone(),
                r.company_id.clone(),
            )?,
        )
        .await?
        .ok_or_else(changed)?
    };
    let workspace = WorkspaceLineageFact {
        company_id: r.company_id.clone(),
        branch_id: requested.branch().map(|n| n.id.clone()),
        department_id: requested.department().map(|n| n.id.clone()),
        branch_slug: requested.branch().map(|n| n.slug.clone()),
        department_slug: requested.department().map(|n| n.slug.clone()),
    };
    let mut organization_image = vec![hierarchy(&company), hierarchy(&requested)];
    let mut raw = Vec::new();
    let mut choices = Vec::new();
    let mut size = 0usize;
    for row in rows {
        let image: Value = row
            .try_get::<Option<Value>, _>("image")?
            .ok_or_else(unavailable)?;
        let active: bool = row.try_get("active")?;
        size = size
            .checked_add(image.to_string().len())
            .ok_or_else(unavailable)?;
        if size > 16 * 1024 * 1024 {
            return Err(unavailable());
        }
        let a: Assignment = serde_json::from_value(image.clone()).map_err(|_| unavailable())?;
        raw.push(json!([image, active]));
        if !active {
            continue;
        }
        let matching = definitions
            .iter()
            .filter(|role| role_matches_assignment(role, &a))
            .collect::<Vec<_>>();
        if matching.len() > 1 {
            return Err(unavailable());
        }
        let Some(role) = matching.first() else {
            continue;
        };
        if !role_usable_at_scope(role, &a.scope_kind) {
            continue;
        }
        let kind = work_scope_kind(&a.scope_kind)?;
        let context = match kind {
            WorkScopeKind::Holding => company.clone(),
            _ => {
                let id = RecordId::new(a.scope_node_id.clone().ok_or_else(unavailable)?)?;
                match organization
                    .scope_node_context(
                        &r.company_id,
                        if kind == WorkScopeKind::Branch {
                            NodeKind::Branch
                        } else {
                            NodeKind::Department
                        },
                        &id,
                    )
                    .await
                {
                    Ok(context) => context,
                    Err(Error::Business(e)) if e.kind == FailureKind::NotFound => continue,
                    Err(e) => return Err(e),
                }
            }
        };
        organization_image.push(hierarchy(&context));
        if a.user_id != r.user_id.as_str()
            || a.company_id != r.company_id.as_str()
            || !(1..=MAX_SAFE_INTEGER).contains(&a.version)
        {
            return Err(unavailable());
        }
        let assignment = WorkAssignmentFact {
            id: AssignmentId::new(a.id)?,
            user_id: r.user_id.clone(),
            company_id: r.company_id.clone(),
            role: a.role,
            modules: serde_json::from_str(&a.modules_json).map_err(|_| unavailable())?,
            scope_kind: kind,
            scope_node_id: a.scope_node_id.map(RecordId::new).transpose()?,
            version: a.version,
            valid_from: a.valid_from,
            valid_until: a.valid_until,
            revoked: a.revoked_at.is_some(),
        };
        choices.push(AccountWorkRoleChoice {
            assignment,
            label: choice_label(
                &role.name,
                &company.company().display_name,
                context.branch().map(|n| n.display_name.as_str()),
                context.department().map(|n| n.display_name.as_str()),
            ),
            branch_id: context.branch().map(|n| n.id.clone()),
            branch_slug: context.branch().map(|n| n.slug.clone()),
            department_slug: context.department().map(|n| n.slug.clone()),
        });
    }
    if choices.is_empty() && !allow_empty {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "WORKSPACE_UNAVAILABLE",
            "That workspace is unavailable.",
        )
        .into());
    }
    Ok(Captured {
        image: Image {
            iam: json!([raw, roles]),
            organization: organization_image,
            selection,
        },
        choices,
        workspace,
        selection: selected,
        user_id: r.user_id.clone(),
    })
}
#[derive(Debug, serde::Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct AccountWorkspaceChoice {
    #[cfg_attr(
        feature = "contracts",
        ts(type = r#""holding" | "branch" | "department""#)
    )]
    pub kind: &'static str,
    pub id: String,
    pub label: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub inherited: bool,
}
pub struct CurrentAccountWorkRoles {
    unit: (String, i32, String, String),
    captured: Captured,
    allow_empty: bool,
}
impl CurrentAccountWorkRoles {
    pub fn company_name(&self) -> &str {
        &self.captured.image.organization[1].0.display_name
    }
    pub fn company_slug(&self) -> &str {
        &self.captured.image.organization[1].0.slug
    }
    pub fn branch_name(&self) -> Option<&str> {
        self.captured.image.organization[1]
            .1
            .as_ref()
            .map(|n| n.display_name.as_str())
    }
    pub fn department_name(&self) -> Option<&str> {
        self.captured.image.organization[1]
            .2
            .as_ref()
            .map(|n| n.display_name.as_str())
    }
    pub async fn workspace_choices(
        &self,
        c: &mut PgConnection,
        scope: &HoldingAccountWorkScope,
        now: i64,
    ) -> Result<Vec<AccountWorkspaceChoice>, Error> {
        self.require_current(c, scope, now).await?;
        let r = scope.request();
        let mut result = Vec::new();
        if self
            .choices()
            .any(|g| g.assignment.scope_kind == WorkScopeKind::Holding)
        {
            result.push(holding_workspace_choice(r.company_id.as_str()));
        }
        for context in PgOrganizationReader::new(r.holding_id.clone(), c)
            .workspace_lineages(&r.company_id)
            .await?
        {
            let w = WorkspaceLineageFact {
                company_id: r.company_id.clone(),
                branch_id: context.branch().map(|n| n.id.clone()),
                department_id: context.department().map(|n| n.id.clone()),
                branch_slug: context.branch().map(|n| n.slug.clone()),
                department_slug: context.department().map(|n| n.slug.clone()),
            };
            if !self
                .choices()
                .any(|g| assignment_applies(&g.assignment, &w))
            {
                continue;
            }
            let (kind, node) = if let Some(n) = context.department() {
                (WorkScopeKind::Department, n)
            } else {
                (WorkScopeKind::Branch, context.branch().ok_or_else(changed)?)
            };
            let exact = exact_choice(&self.captured.choices, kind, &node.id);
            result.push(AccountWorkspaceChoice {
                kind: if kind == WorkScopeKind::Branch {
                    "branch"
                } else {
                    "department"
                },
                id: node.id.as_str().into(),
                label: node.display_name.clone(),
                branch_slug: w.branch_slug,
                department_slug: w.department_slug,
                inherited: !exact,
            });
        }
        Ok(result)
    }
    pub fn workspace(&self) -> &WorkspaceLineageFact {
        &self.captured.workspace
    }
    pub fn choices(&self) -> impl Iterator<Item = &AccountWorkRoleChoice> {
        self.captured.choices.iter()
    }
    pub fn eligible(&self) -> impl Iterator<Item = &AccountWorkRoleChoice> {
        self.captured
            .choices
            .iter()
            .filter(|c| assignment_applies(&c.assignment, &self.captured.workspace))
    }
    /// Published role permissions for an eligible candidate in this read unit.
    /// No selected context or business authority is minted.
    pub async fn eligible_role_permissions(
        &self,
        c: &mut PgConnection,
        assignment_id: &AssignmentId,
        version: i64,
        permissions: &[&str],
    ) -> Result<Option<Vec<bool>>, Error> {
        if super::selected_command_authority::selected_unit(c).await? != self.unit {
            return Err(changed());
        }
        let Some(role) = self
            .eligible()
            .map(AccountWorkRoleChoice::assignment)
            .find(|role| &role.id == assignment_id && role.version == version)
        else {
            return Ok(None);
        };
        let result = sqlx::query_scalar(
            "SELECT iam_role_allows($1,$2,p.permission)
             FROM unnest($3::text[]) WITH ORDINALITY p(permission,position) ORDER BY p.position",
        )
        .bind(&role.role)
        .bind(role.company_id.as_str())
        .bind(permissions)
        .fetch_all(c)
        .await?;
        Ok(Some(result))
    }

    pub fn selection(&self) -> Option<&AccountWorkSelection> {
        self.captured.selection.as_ref()
    }
    pub fn user_id(&self) -> &UserId {
        &self.captured.user_id
    }
    pub async fn require_current(
        &self,
        c: &mut PgConnection,
        scope: &HoldingAccountWorkScope,
        now: i64,
    ) -> Result<(), Error> {
        scope.require_current(c, now).await?;
        let actual = capture(self.allow_empty, c, scope, now)
            .await
            .map_err(|e| match e {
                Error::Business(_) => changed(),
                other => other,
            })?;
        if super::selected_command_authority::selected_unit(c).await? != self.unit
            || actual.image != self.captured.image
        {
            return Err(changed());
        }
        Ok(())
    }
    pub async fn select(
        self,
        c: &mut PgConnection,
        scope: &HoldingAccountWorkScope,
        id: &AssignmentId,
        version: i64,
        revision: i64,
        now: i64,
    ) -> Result<RetainedAccountWorkSelection, Error> {
        self.select_inner(c, scope, id, version, revision, now, false)
            .await
    }
    pub async fn select_restoring(
        self,
        c: &mut PgConnection,
        scope: &HoldingAccountWorkScope,
        id: &AssignmentId,
        version: i64,
        revision: i64,
        now: i64,
    ) -> Result<RetainedAccountWorkSelection, Error> {
        self.select_inner(c, scope, id, version, revision, now, true)
            .await
    }
    async fn select_inner(
        self,
        c: &mut PgConnection,
        scope: &HoldingAccountWorkScope,
        id: &AssignmentId,
        version: i64,
        revision: i64,
        now: i64,
        restoring: bool,
    ) -> Result<RetainedAccountWorkSelection, Error> {
        self.require_current(c, scope, now).await?;
        let request = scope.request();
        if revision != self.selection().map_or(0, |s| s.revision) || revision >= MAX_SAFE_INTEGER {
            return Err(changed());
        }
        let choice = if restoring {
            saved_choice(&self, id, version)
        } else {
            selectable_choice(&self, id, version)
        }
        .cloned()
        .ok_or_else(changed)?;
        if retained_selection(self.selection(), id, version, revision, now) {
            return Ok(RetainedAccountWorkSelection {
                current: self,
                choice,
                changed: false,
            });
        }
        sqlx::query("SELECT set_config('erpx.work_selection_runtime','native-rust',true)")
            .execute(&mut *c)
            .await?;
        sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,expires_at,updated_at)VALUES($1,$2,$3,$4,$5)ON CONFLICT DO NOTHING").bind(request.session_id.as_str()).bind(request.user_id.as_str()).bind(request.company_id.as_str()).bind(request.session_expires_at).bind(now).execute(&mut *c).await?;
        let updated=sqlx::query("UPDATE active_work_contexts SET assignment_id=$1,assignment_version=$2,revision=revision+1,expires_at=$3,updated_at=$4 WHERE session_id=$5 AND user_id=$6 AND company_id=$7 AND revision=$8").bind(id.as_str()).bind(version).bind(request.session_expires_at).bind(now).bind(request.session_id.as_str()).bind(request.user_id.as_str()).bind(request.company_id.as_str()).bind(revision).execute(&mut *c).await?;
        if updated.rows_affected() != 1 {
            return Err(changed());
        }
        let after = capture(false, c, scope, now).await?;
        let expected = json!({"session_id":request.session_id.as_str(),"user_id":request.user_id.as_str(),"company_id":request.company_id.as_str(),"assignment_id":id.as_str(),"assignment_version":version,"revision":revision+1,"expires_at":request.session_expires_at,"updated_at":now});
        if after.image.iam != self.captured.image.iam
            || after.image.organization != self.captured.image.organization
            || after.image.selection.as_ref() != Some(&expected)
        {
            return Err(changed());
        }
        let current = CurrentAccountWorkRoles {
            unit: self.unit,
            captured: after,
            allow_empty: false,
        };
        current.require_current(c, scope, now).await?;
        Ok(RetainedAccountWorkSelection {
            current,
            choice,
            changed: true,
        })
    }
}
pub struct RetainedAccountWorkSelection {
    changed: bool,
    current: CurrentAccountWorkRoles,
    choice: AccountWorkRoleChoice,
}
impl RetainedAccountWorkSelection {
    pub fn changed(&self) -> bool {
        self.changed
    }
    pub fn current(&self) -> &CurrentAccountWorkRoles {
        &self.current
    }
    pub fn chosen(&self) -> &AccountWorkRoleChoice {
        &self.choice
    }
    pub fn audit_authority(&self) -> Value {
        let a = &self.choice.assignment;
        let s = self
            .current
            .selection()
            .expect("a selected row was retained");
        json!({"role":a.role,"assignmentId":a.id.as_str(),"assignmentVersion":a.version,"companyId":a.company_id.as_str(),"scopeKind":match a.scope_kind{WorkScopeKind::Holding=>"holding",WorkScopeKind::Branch=>"branch",WorkScopeKind::Department=>"department"},"scopeNodeId":a.scope_node_id.as_ref().map(RecordId::as_str),"revision":s.revision})
    }
    pub async fn require_current(
        &self,
        c: &mut PgConnection,
        scope: &HoldingAccountWorkScope,
        now: i64,
    ) -> Result<(), Error> {
        self.current.require_current(c, scope, now).await
    }
}
pub async fn read_account_work_roles(
    c: &mut PgConnection,
    scope: &HoldingAccountWorkScope,
    now: i64,
    allow_empty: bool,
) -> Result<CurrentAccountWorkRoles, Error> {
    Ok(CurrentAccountWorkRoles {
        unit: super::selected_command_authority::selected_unit(c).await?,
        captured: capture(allow_empty, c, scope, now).await?,
        allow_empty,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        AccountWorkRoleChoice, AccountWorkSelection, Assignment, Captured, CurrentAccountWorkRoles,
        Image, MAX_SAFE_INTEGER, RetainedAccountWorkSelection, Role, changed, choice_label,
        exact_choice, holding_workspace_choice, parse_work_selection, retained_selection,
        role_matches_assignment, role_usable_at_scope, saved_choice, selectable_choice,
        unavailable,
        work_scope_kind,
    };
    use crate::domain::work_context::{WorkAssignmentFact, WorkScopeKind, WorkspaceLineageFact};
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, FailureKind, RecordId, UserId,
    };
    use serde_json::{Value, json};

    fn code_of(error: &super::Error) -> (&'static str, FailureKind) {
        let super::Error::Business(error) = error else {
            panic!("expected business error");
        };
        (error.code, error.kind)
    }
    fn row(overrides: Value) -> Value {
        let mut base = json!({
            "user_id": "u-1",
            "session_id": "s-1",
            "company_id": "co-1",
            "assignment_id": "a-1",
            "assignment_version": 3,
            "revision": 7,
            "expires_at": 4_102_444_800_000i64,
        });
        base.as_object_mut()
            .unwrap()
            .extend(overrides.as_object().unwrap().clone());
        base
    }
    fn parse(value: &Value) -> Result<AccountWorkSelection, super::Error> {
        parse_work_selection(value, "u-1", "s-1", "co-1")
    }
    fn raw_assignment(role: &str, scope_kind: &str) -> Assignment {
        Assignment {
            id: "a-1".into(),
            user_id: "u-1".into(),
            company_id: "co-1".into(),
            role: role.into(),
            modules_json: "[]".into(),
            scope_kind: scope_kind.into(),
            scope_node_id: None,
            version: 1,
            valid_from: 0,
            valid_until: 9_999,
            revoked_at: None,
        }
    }
    fn raw_role(
        id: &str,
        company_id: &str,
        status: &str,
        published_revision: i64,
        scopes: &[&str],
    ) -> Role {
        Role {
            id: id.into(),
            company_id: company_id.into(),
            name: "Employee".into(),
            published_revision,
            status: status.into(),
            scopes: scopes.iter().map(|s| s.to_string()).collect(),
        }
    }
    fn fact(id: &str, kind: WorkScopeKind, node: Option<&str>) -> WorkAssignmentFact {
        fact_in(id, kind, node, "co-1", 1)
    }
    fn fact_in(
        id: &str,
        kind: WorkScopeKind,
        node: Option<&str>,
        company_id: &str,
        version: i64,
    ) -> WorkAssignmentFact {
        WorkAssignmentFact {
            id: AssignmentId::new(id).unwrap(),
            user_id: UserId::new("u-1").unwrap(),
            company_id: CompanyId::new(company_id).unwrap(),
            role: "employee".into(),
            modules: vec![],
            scope_kind: kind,
            scope_node_id: node.map(|n| RecordId::new(n).unwrap()),
            version,
            valid_from: 0,
            valid_until: 9_999,
            revoked: false,
        }
    }
    fn choice(assignment: WorkAssignmentFact) -> AccountWorkRoleChoice {
        AccountWorkRoleChoice {
            assignment,
            label: "L".into(),
            branch_id: None,
            branch_slug: None,
            department_slug: None,
        }
    }
    fn workspace(
        branch: Option<&str>,
        branch_slug: Option<&str>,
        department: Option<&str>,
        department_slug: Option<&str>,
    ) -> WorkspaceLineageFact {
        WorkspaceLineageFact {
            company_id: CompanyId::new("co-1").unwrap(),
            branch_id: branch.map(|b| RecordId::new(b).unwrap()),
            department_id: department.map(|d| RecordId::new(d).unwrap()),
            branch_slug: branch_slug.map(str::to_string),
            department_slug: department_slug.map(str::to_string),
        }
    }
    fn current(
        choices: Vec<AccountWorkRoleChoice>,
        workspace: WorkspaceLineageFact,
        selection: Option<AccountWorkSelection>,
    ) -> CurrentAccountWorkRoles {
        CurrentAccountWorkRoles {
            unit: ("s-1".into(), 1, "u-1".into(), "co-1".into()),
            captured: Captured {
                image: Image {
                    iam: json!([]),
                    organization: vec![],
                    selection: None,
                },
                choices,
                workspace,
                selection,
                user_id: UserId::new("u-1").unwrap(),
            },
            allow_empty: true,
        }
    }
    fn stored(
        id: Option<&str>,
        version: Option<i64>,
        revision: i64,
        expires_at: i64,
    ) -> AccountWorkSelection {
        AccountWorkSelection {
            assignment_id: id.map(str::to_string),
            assignment_version: version,
            revision,
            expires_at,
        }
    }

    /// Retained TS transport codes selected-role failures as
    /// 409 WORK_CONTEXT_CHANGED; unreadable snapshots stay unavailable.
    #[test]
    fn account_work_error_codes_match_retained_ts() {
        let error = changed();
        let (code, kind) = code_of(&error);
        assert_eq!(code, "WORK_CONTEXT_CHANGED");
        assert_eq!(kind, FailureKind::Conflict);
        let super::Error::Business(error) = &error else {
            panic!("expected business error");
        };
        assert_eq!(
            error.message,
            "Your access or work role changed. Review and choose again."
        );
        let error = unavailable();
        let (code, kind) = code_of(&error);
        assert_eq!(code, "ACCOUNT_ACCESS_UNAVAILABLE");
        assert_eq!(kind, FailureKind::Unavailable);
    }

    #[test]
    fn account_work_selection_parses_retained_ts_shape() {
        let parsed = parse(&row(json!({}))).unwrap();
        assert_eq!(parsed.assignment_id.as_deref(), Some("a-1"));
        assert_eq!(parsed.assignment_version, Some(3));
        assert_eq!(parsed.revision, 7);
        assert_eq!(parsed.expires_at, 4_102_444_800_000);
        let parsed = parse(&row(json!({
            "assignment_id": null, "assignment_version": null, "revision": 0
        })))
        .unwrap();
        assert_eq!(parsed.assignment_id, None);
        assert_eq!(parsed.assignment_version, None);
        assert_eq!(parsed.revision, 0);
    }

    #[test]
    fn account_work_selection_rejects_identity_mismatch() {
        for overrides in [
            json!({"user_id": "u-2"}),
            json!({"session_id": "s-2"}),
            json!({"company_id": "co-2"}),
        ] {
            let error = parse(&row(overrides)).unwrap_err();
            assert_eq!(
                code_of(&error),
                ("WORK_CONTEXT_CHANGED", FailureKind::Conflict)
            );
        }
    }

    /// TS `integer(v, min)` is `Number.isSafeInteger(v) && v >= min`: version
    /// and expiry start at 1, revision at 0, all capped at MAX_SAFE_INTEGER.
    /// Expiry was previously unbounded; 0 or negative now fails closed.
    #[test]
    fn account_work_selection_enforces_ts_integer_bounds() {
        for overrides in [
            json!({"assignment_version": 0}),
            json!({"assignment_version": MAX_SAFE_INTEGER + 1}),
            json!({"assignment_version": 1.5}),
            json!({"revision": -1}),
            json!({"revision": MAX_SAFE_INTEGER + 1}),
            json!({"expires_at": 0}),
            json!({"expires_at": -5}),
            json!({"expires_at": MAX_SAFE_INTEGER + 1}),
            json!({"expires_at": "soon"}),
        ] {
            let error = parse(&row(overrides)).unwrap_err();
            assert_eq!(
                code_of(&error),
                ("WORK_CONTEXT_CHANGED", FailureKind::Conflict)
            );
        }
        let parsed = parse(&row(json!({
            "assignment_version": MAX_SAFE_INTEGER,
            "revision": MAX_SAFE_INTEGER,
            "expires_at": MAX_SAFE_INTEGER,
        })))
        .unwrap();
        assert_eq!(parsed.expires_at, MAX_SAFE_INTEGER);
        assert!(parse(&row(json!({"expires_at": 1}))).is_ok());
    }

    /// TS `text()` requires a non-empty string of at most 8192 UTF-8 bytes
    /// (or null). Empty and oversized stored ids previously parsed through.
    #[test]
    fn account_work_selection_enforces_ts_text_bound() {
        for overrides in [
            json!({"assignment_id": ""}),
            json!({"assignment_id": "a".repeat(8193)}),
            json!({"assignment_id": "é".repeat(4097)}),
            json!({"assignment_id": 42}),
        ] {
            let error = parse(&row(overrides)).unwrap_err();
            assert_eq!(
                code_of(&error),
                ("WORK_CONTEXT_CHANGED", FailureKind::Conflict)
            );
        }
        assert!(parse(&row(json!({"assignment_id": "a".repeat(8192)}))).is_ok());
        assert!(parse(&row(json!({"assignment_id": "é".repeat(4096)}))).is_ok());
        assert!(parse(&row(json!({"assignment_id": null}))).is_ok());
    }

    /// Wire selection keys are the camelCase fields validated by the
    /// retained TS transport and mapped by its work-role-store adapter.
    #[test]
    fn account_work_selection_serializes_camel_case() {
        let value = serde_json::to_value(stored(Some("a-1"), Some(3), 7, 100)).unwrap();
        assert_eq!(
            value,
            json!({"assignmentId": "a-1", "assignmentVersion": 3, "revision": 7, "expiresAt": 100})
        );
        let value = serde_json::to_value(stored(None, None, 0, 100)).unwrap();
        assert_eq!(
            value,
            json!({"assignmentId": null, "assignmentVersion": null, "revision": 0, "expiresAt": 100})
        );
    }

    #[test]
    fn account_work_scope_kind_matches_retained_strings() {
        assert_eq!(work_scope_kind("holding").unwrap(), WorkScopeKind::Holding);
        assert_eq!(work_scope_kind("branch").unwrap(), WorkScopeKind::Branch);
        assert_eq!(
            work_scope_kind("department").unwrap(),
            WorkScopeKind::Department
        );
        for kind in ["Holding", "", "platform", "company"] {
            let error = work_scope_kind(kind).unwrap_err();
            assert_eq!(
                code_of(&error),
                ("ACCOUNT_ACCESS_UNAVAILABLE", FailureKind::Unavailable)
            );
        }
    }

    #[test]
    fn account_work_role_matching_mirrors_published_role_rule() {
        let assignment = raw_assignment("employee", "branch");
        assert!(role_matches_assignment(
            &raw_role("employee", "co-1", "active", 1, &["branch"]),
            &assignment
        ));
        assert!(role_matches_assignment(
            &raw_role("employee", "*", "active", 1, &["branch"]),
            &assignment
        ));
        assert!(!role_matches_assignment(
            &raw_role("employee", "co-2", "active", 1, &["branch"]),
            &assignment
        ));
        assert!(!role_matches_assignment(
            &raw_role("employee", "co-1", "draft", 1, &["branch"]),
            &assignment
        ));
        assert!(!role_matches_assignment(
            &raw_role("manager", "co-1", "active", 1, &["branch"]),
            &assignment
        ));
    }

    #[test]
    fn account_work_role_usable_requires_published_revision_and_scope() {
        assert!(role_usable_at_scope(
            &raw_role("employee", "co-1", "active", 1, &["holding", "branch"]),
            "branch"
        ));
        assert!(!role_usable_at_scope(
            &raw_role("employee", "co-1", "active", 0, &["branch"]),
            "branch"
        ));
        assert!(!role_usable_at_scope(
            &raw_role("employee", "co-1", "active", 1, &["holding"]),
            "branch"
        ));
        assert!(!role_usable_at_scope(
            &raw_role("employee", "co-1", "active", 1, &[]),
            "branch"
        ));
    }

    #[test]
    fn account_work_choice_label_joins_present_names() {
        assert_eq!(
            choice_label("Employee", "Acme", None, None),
            "Employee · Acme"
        );
        assert_eq!(
            choice_label("Employee", "Acme", Some("West"), None),
            "Employee · Acme · West"
        );
        assert_eq!(
            choice_label("Employee", "Acme", None, Some("Labs")),
            "Employee · Acme · Labs"
        );
        assert_eq!(
            choice_label("Employee", "Acme", Some("West"), Some("Labs")),
            "Employee · Acme · West · Labs"
        );
    }

    /// Mirrors retained TS `assignmentApplies`: holding applies everywhere,
    /// branch applies at/below its node, department only at its node, and a
    /// different Company never applies.
    #[test]
    fn account_work_eligible_matches_assignment_applies() {
        let choices = vec![
            choice(fact("a-hold", WorkScopeKind::Holding, None)),
            choice(fact("a-br1", WorkScopeKind::Branch, Some("b-1"))),
            choice(fact("a-br2", WorkScopeKind::Branch, Some("b-2"))),
            choice(fact("a-dep1", WorkScopeKind::Department, Some("d-1"))),
            choice(fact("a-none", WorkScopeKind::Branch, None)),
            choice(fact_in("a-other", WorkScopeKind::Holding, None, "co-2", 1)),
        ];
        let eligible_ids = |workspace| {
            current(choices.clone(), workspace, None)
                .eligible()
                .map(|c| c.assignment().id.as_str().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(eligible_ids(workspace(None, None, None, None)), ["a-hold"]);
        assert_eq!(
            eligible_ids(workspace(Some("b-1"), Some("west"), None, None)),
            ["a-hold", "a-br1"]
        );
        assert_eq!(
            eligible_ids(workspace(
                Some("b-1"),
                Some("west"),
                Some("d-1"),
                Some("labs")
            )),
            ["a-hold", "a-br1", "a-dep1"]
        );
        assert_eq!(
            eligible_ids(workspace(
                Some("b-2"),
                Some("east"),
                Some("d-9"),
                Some("ops")
            )),
            ["a-hold", "a-br2"]
        );
    }

    #[test]
    fn account_work_selectable_choice_requires_current_company_and_workspace() {
        let choices = vec![
            choice(fact("a-hold", WorkScopeKind::Holding, None)),
            choice(fact("a-br1", WorkScopeKind::Branch, Some("b-1"))),
            choice(fact("a-br2", WorkScopeKind::Branch, Some("b-2"))),
            choice(fact("a-dep1", WorkScopeKind::Department, Some("d-1"))),
            choice(fact_in("a-other", WorkScopeKind::Holding, None, "co-2", 3)),
        ];
        let selectable = |workspace, id: &str, version: i64| {
            selectable_choice(
                &current(choices.clone(), workspace, None),
                &AssignmentId::new(id).unwrap(),
                version,
            )
            .map(|c| c.assignment().id.as_str().to_owned())
        };
        let branch = workspace(Some("b-1"), Some("west"), None, None);
        assert_eq!(selectable(branch.clone(), "a-hold", 1).as_deref(), Some("a-hold"));
        assert_eq!(selectable(branch.clone(), "a-br1", 1).as_deref(), Some("a-br1"));
        assert_eq!(selectable(branch.clone(), "a-br2", 1), None);
        assert_eq!(selectable(branch.clone(), "a-dep1", 1), None);
        assert_eq!(selectable(branch, "a-other", 3), None);
        let holding = workspace(None, None, None, None);
        assert_eq!(
            selectable(holding.clone(), "a-hold", 1).as_deref(),
            Some("a-hold")
        );
        assert_eq!(selectable(holding, "a-br1", 1), None);
        let department = workspace(Some("b-1"), Some("west"), Some("d-1"), Some("labs"));
        assert_eq!(
            selectable(department.clone(), "a-dep1", 1).as_deref(),
            Some("a-dep1")
        );
        assert_eq!(selectable(department, "a-br1", 2), None);
    }

    #[test]
    fn account_work_saved_choice_preserves_restore_pick() {
        let roles = current(
            vec![
                choice(fact("a-br1", WorkScopeKind::Branch, Some("b-1"))),
                choice(fact("a-br2", WorkScopeKind::Branch, Some("b-2"))),
            ],
            workspace(Some("b-1"), Some("west"), None, None),
            None,
        );
        let saved = |id: &str, version: i64| {
            saved_choice(&roles, &AssignmentId::new(id).unwrap(), version)
                .map(|c| c.assignment().id.as_str().to_owned())
        };
        assert_eq!(saved("a-br2", 1).as_deref(), Some("a-br2"));
        assert_eq!(saved("a-br1", 1).as_deref(), Some("a-br1"));
        assert_eq!(saved("a-br2", 2), None);
        assert_eq!(saved("a-gone", 1), None);
        assert_eq!(
            selectable_choice(&roles, &AssignmentId::new("a-br2").unwrap(), 1)
                .map(|c| c.assignment().id.as_str()),
            None
        );
    }

    /// Retaining an unchanged selection requires the exact assignment,
    /// version and revision plus an expiry still in the future.
    #[test]
    fn account_work_retained_selection_requires_unexpired_exact_match() {
        let id = AssignmentId::new("a-1").unwrap();
        let exact = stored(Some("a-1"), Some(3), 7, 200);
        assert!(retained_selection(Some(&exact), &id, 3, 7, 199));
        assert!(!retained_selection(Some(&exact), &id, 3, 7, 200));
        assert!(!retained_selection(Some(&exact), &id, 3, 7, 201));
        assert!(!retained_selection(None, &id, 3, 7, 100));
        assert!(!retained_selection(
            Some(&stored(None, None, 7, 200)),
            &id,
            3,
            7,
            100
        ));
        assert!(!retained_selection(
            Some(&stored(Some("a-2"), Some(3), 7, 200)),
            &id,
            3,
            7,
            100
        ));
        assert!(!retained_selection(Some(&exact), &id, 4, 7, 100));
        assert!(!retained_selection(Some(&exact), &id, 3, 8, 100));
    }

    #[test]
    fn account_work_holding_choice_shape() {
        let choice = holding_workspace_choice("co-1");
        assert_eq!(choice.kind, "holding");
        assert_eq!(choice.id, "co-1");
        assert_eq!(choice.label, "Holding");
        assert_eq!(choice.branch_slug, None);
        assert_eq!(choice.department_slug, None);
        assert!(!choice.inherited);
        assert_eq!(
            serde_json::to_value(&choice).unwrap(),
            json!({
                "kind": "holding", "id": "co-1", "label": "Holding",
                "branchSlug": null, "departmentSlug": null, "inherited": false
            })
        );
    }

    #[test]
    fn account_work_exact_choice_drives_inherited() {
        let choices = vec![
            choice(fact("a-hold", WorkScopeKind::Holding, None)),
            choice(fact("a-br1", WorkScopeKind::Branch, Some("b-1"))),
            choice(fact("a-dep1", WorkScopeKind::Department, Some("d-1"))),
        ];
        let node = RecordId::new("b-1").unwrap();
        assert!(exact_choice(&choices, WorkScopeKind::Branch, &node));
        assert!(!exact_choice(&choices, WorkScopeKind::Department, &node));
        let node = RecordId::new("d-1").unwrap();
        assert!(exact_choice(&choices, WorkScopeKind::Department, &node));
        assert!(!exact_choice(&[], WorkScopeKind::Branch, &node));
    }

    #[test]
    fn account_work_audit_authority_shape() {
        let retained = RetainedAccountWorkSelection {
            changed: true,
            current: current(
                vec![],
                workspace(None, None, None, None),
                Some(stored(Some("a-1"), Some(3), 7, 200)),
            ),
            choice: choice(fact_in(
                "a-1",
                WorkScopeKind::Branch,
                Some("b-1"),
                "co-1",
                3,
            )),
        };
        assert!(retained.changed());
        assert_eq!(
            retained.audit_authority(),
            json!({
                "role": "employee", "assignmentId": "a-1", "assignmentVersion": 3,
                "companyId": "co-1", "scopeKind": "branch", "scopeNodeId": "b-1",
                "revision": 7
            })
        );
        let retained = RetainedAccountWorkSelection {
            changed: false,
            current: current(
                vec![],
                workspace(None, None, None, None),
                Some(stored(Some("a-1"), Some(3), 7, 200)),
            ),
            choice: choice(fact_in("a-1", WorkScopeKind::Holding, None, "co-1", 3)),
        };
        assert!(!retained.changed());
        assert_eq!(
            retained.audit_authority(),
            json!({
                "role": "employee", "assignmentId": "a-1", "assignmentVersion": 3,
                "companyId": "co-1", "scopeKind": "holding", "scopeNodeId": null,
                "revision": 7
            })
        );
    }
}
