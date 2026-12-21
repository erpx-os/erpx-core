use crate::domain::menu_impact::{MenuHumanDecision, MenuImpactLevel};
use crate::domain::supplementary_menu::{
    ApprovedFields, MAX_APPROVED_FIELDS, MenuDefinition, MenuDefinitionState,
};
use crate::domain::workspace_document::WorkspaceDocument;
use crate::domain::workspace_impact::{
    ApprovalRouteKind, WorkspaceDecision, WorkspaceImpactAssessment, WorkspaceImpactDecision,
    apply_decision, assess_workspace_revision,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeSet;

pub type WorkspaceRevisionError = PgTransactionError<BusinessError>;

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceRevisionRecord {
    pub document: WorkspaceDocument,
    pub created_by: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceActivePointer {
    pub company_id: String,
    pub workspace_id: String,
    pub menu_id: String,
    pub version: i64,
    pub pointer_version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceRevisionInsert {
    Inserted,
    Replayed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspacePublishRequest {
    pub company_id: String,
    pub workspace_id: String,
    pub candidate_version: i64,
    pub expected_pointer_version: i64,
    pub decision: WorkspaceDecision,
    pub approved_fields: BTreeSet<String>,
    pub actor_id: String,
    pub now: i64,
}

const MAX_SAFE: i64 = 9_007_199_254_740_991;
const ORGANIZATION_PERMISSION: &str = "organization.manage";
const GRANT_TTL_MS: i64 = 300_000;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_REVISION_INPUT_INVALID", message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, code, message)
}

fn forbidden(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_REVISION_NOT_AUTHORIZED",
        message,
    )
}

fn stored_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_REVISION_STORED_INVALID",
        "The stored workspace document revision is unavailable.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn input_valid(company_id: &str, workspace_id: &str, version: i64) -> bool {
    bounded(company_id, 180) && bounded(workspace_id, 180) && (1..=MAX_SAFE).contains(&version)
}

fn hash_valid(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn approved(approved_fields: &BTreeSet<String>) -> ApprovedFields {
    ApprovedFields::new(approved_fields.iter().cloned())
}

fn serialized(document: &WorkspaceDocument) -> Result<String, WorkspaceRevisionError> {
    let err = || invalid("Provide a valid supplementary workspace document.");
    let value = serde_json::to_value(document).map_err(|_| WorkspaceRevisionError::from(err()))?;
    let Some(object) = value.as_object() else {
        return Err(err().into());
    };
    if object.get("id") != Some(&Value::String(document.id.clone()))
        || object.get("companyId") != Some(&Value::String(document.company_id.clone()))
        || object.get("menuId") != Some(&Value::String(document.menu_id.clone()))
        || object.get("version") != Some(&Value::Number(document.version.into()))
        || object.get("state") != Some(&Value::String(document.state.as_str().to_owned()))
        || !object.get("title").is_some_and(Value::is_string)
        || !object.get("pages").is_some_and(Value::is_array)
    {
        return Err(err().into());
    }
    serde_json::to_string(&value).map_err(|_| err().into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Publish,
    Rollback,
}

fn require_direction(
    direction: Direction,
    candidate_version: i64,
    active_version: Option<i64>,
) -> Result<(), WorkspaceRevisionError> {
    match (direction, active_version) {
        (Direction::Publish, Some(active)) if candidate_version < active => Err(conflict(
            "WORKSPACE_REVISION_VERSION_NOT_ADVANCING",
            "Publish only a workspace document revision newer than the active revision; use rollback for an older revision.",
        )
        .into()),
        (Direction::Publish, _) => Ok(()),
        (Direction::Rollback, Some(active)) if candidate_version < active => Ok(()),
        (Direction::Rollback, _) => Err(conflict(
            "WORKSPACE_REVISION_NOT_A_ROLLBACK",
            "Roll back only to a workspace document revision older than the active revision.",
        )
        .into()),
    }
}

fn require_identity(
    request: &WorkspacePublishRequest,
    candidate: &WorkspaceDocument,
    baseline: &WorkspaceDocument,
    assessment: &WorkspaceImpactAssessment,
) -> Result<(), WorkspaceRevisionError> {
    if candidate.company_id != request.company_id
        || candidate.id != request.workspace_id
        || candidate.version != request.candidate_version
        || baseline.id != candidate.id
        || baseline.company_id != candidate.company_id
        || assessment.company_id != request.company_id
        || assessment.workspace_id != request.workspace_id
        || assessment.candidate_version != candidate.version
        || assessment.baseline_version != baseline.version
        || assessment.candidate_hash != candidate.content_hash()
        || assessment.baseline_hash != baseline.content_hash()
    {
        return Err(stored_invalid().into());
    }
    Ok(())
}

fn stored_document(
    row: &sqlx::postgres::PgRow,
    company_id: &str,
    workspace_id: &str,
) -> Result<WorkspaceRevisionRecord, WorkspaceRevisionError> {
    let stored_company: String = row.try_get("company_id")?;
    let stored_workspace: String = row.try_get("workspace_id")?;
    let stored_menu: String = row.try_get("menu_id")?;
    let stored_version: i64 = row.try_get("version")?;
    let stored_state: String = row.try_get("state")?;
    let stored_hash: String = row.try_get("content_hash")?;
    let value: Value = row.try_get("document_json")?;
    let created_by: String = row.try_get("created_by")?;
    let created_at: i64 = row.try_get("created_at")?;
    let document = WorkspaceDocument::parse(&value).map_err(|_| stored_invalid())?;
    if stored_company != company_id
        || stored_workspace != workspace_id
        || !bounded(&stored_company, 180)
        || !bounded(&stored_workspace, 180)
        || !bounded(&stored_menu, 180)
        || !(1..=MAX_SAFE).contains(&stored_version)
        || !matches!(stored_state.as_str(), "draft" | "published" | "disabled")
        || !hash_valid(&stored_hash)
        || !bounded(&created_by, 180)
        || !(1..=MAX_SAFE).contains(&created_at)
        || document.company_id != stored_company
        || document.id != stored_workspace
        || document.menu_id != stored_menu
        || document.version != stored_version
        || document.state.as_str() != stored_state
        || document.content_hash() != stored_hash
    {
        return Err(stored_invalid().into());
    }
    Ok(WorkspaceRevisionRecord {
        document,
        created_by,
        created_at,
    })
}

pub struct PgWorkspaceRevision<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgWorkspaceRevision<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn require_transaction(
        connection: &mut PgConnection,
    ) -> Result<(), WorkspaceRevisionError> {
        if !connection.is_in_transaction() {
            return Err(PersistenceError::new("WORKSPACE_REVISION_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    async fn lock_workspace(
        connection: &mut PgConnection,
        company_id: &str,
        workspace_id: &str,
    ) -> Result<(), WorkspaceRevisionError> {
        let key = format!("workspace-document:{company_id}:{workspace_id}");
        sqlx::query("SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn lock_menu(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<(), WorkspaceRevisionError> {
        let key = format!("supplementary-menu:{company_id}:{menu_id}");
        sqlx::query("SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn published_menu(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<Option<MenuDefinition>, WorkspaceRevisionError> {
        let row = sqlx::query(
            "SELECT definition_json FROM public.supplementary_menu_published WHERE company_id=$1 AND menu_id=$2 FOR UPDATE",
        )
        .bind(company_id)
        .bind(menu_id)
        .fetch_optional(&mut *connection)
        .await?;
        match row {
            Some(row) => {
                let value: Value = row.try_get("definition_json")?;
                MenuDefinition::parse(&value)
                    .map(Some)
                    .map_err(|_| stored_invalid().into())
            }
            None => Ok(None),
        }
    }

    async fn pending_menu(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<Option<MenuDefinition>, WorkspaceRevisionError> {
        let row = sqlx::query(
            "SELECT definition_json FROM public.supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2 FOR UPDATE",
        )
        .bind(company_id)
        .bind(menu_id)
        .fetch_optional(&mut *connection)
        .await?;
        match row {
            Some(row) => {
                let value: Value = row.try_get("definition_json")?;
                MenuDefinition::parse(&value)
                    .map(Some)
                    .map_err(|_| stored_invalid().into())
            }
            None => Ok(None),
        }
    }

    async fn menu_for_document(
        connection: &mut PgConnection,
        document: &WorkspaceDocument,
    ) -> Result<MenuDefinition, WorkspaceRevisionError> {
        Self::lock_menu(connection, &document.company_id, &document.menu_id).await?;
        if document.state == MenuDefinitionState::Published {
            return Self::published_menu(connection, &document.company_id, &document.menu_id)
                .await?
                .ok_or_else(|| {
                    not_found(
                        "WORKSPACE_REVISION_MENU_NOT_FOUND",
                        "No published supplementary menu exists for this workspace document.",
                    )
                    .into()
                });
        }
        if let Some(pending) =
            Self::pending_menu(connection, &document.company_id, &document.menu_id).await?
        {
            return Ok(pending);
        }
        Self::published_menu(connection, &document.company_id, &document.menu_id)
            .await?
            .ok_or_else(|| {
                not_found(
                    "WORKSPACE_REVISION_MENU_NOT_FOUND",
                    "No supplementary menu exists for this workspace document.",
                )
                .into()
            })
    }

    async fn revision_row(
        connection: &mut PgConnection,
        company_id: &str,
        workspace_id: &str,
        version: i64,
    ) -> Result<Option<WorkspaceRevisionRecord>, WorkspaceRevisionError> {
        let row = sqlx::query(
            "SELECT company_id,workspace_id,menu_id,version,state,content_hash,document_json,created_by,created_at FROM public.workspace_document_revisions WHERE company_id=$1 AND workspace_id=$2 AND version=$3",
        )
        .bind(company_id)
        .bind(workspace_id)
        .bind(version)
        .fetch_optional(&mut *connection)
        .await?;
        match row {
            Some(row) => stored_document(&row, company_id, workspace_id).map(Some),
            None => Ok(None),
        }
    }

    fn pointer_row(
        row: &sqlx::postgres::PgRow,
        company_id: &str,
        workspace_id: &str,
    ) -> Result<WorkspaceActivePointer, WorkspaceRevisionError> {
        let pointer = WorkspaceActivePointer {
            company_id: row.try_get("company_id")?,
            workspace_id: row.try_get("workspace_id")?,
            menu_id: row.try_get("menu_id")?,
            version: row.try_get("version")?,
            pointer_version: row.try_get("pointer_version")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        };
        if pointer.company_id != company_id
            || pointer.workspace_id != workspace_id
            || !bounded(&pointer.menu_id, 180)
            || !(1..=MAX_SAFE).contains(&pointer.version)
            || !(1..=MAX_SAFE).contains(&pointer.pointer_version)
            || !(1..=MAX_SAFE).contains(&pointer.created_at)
            || !(1..=MAX_SAFE).contains(&pointer.updated_at)
            || pointer.updated_at < pointer.created_at
        {
            return Err(stored_invalid().into());
        }
        Ok(pointer)
    }

    pub async fn insert_revision(
        &mut self,
        revision: &WorkspaceRevisionRecord,
        approved_fields: &BTreeSet<String>,
    ) -> Result<WorkspaceRevisionInsert, WorkspaceRevisionError> {
        Self::require_transaction(&mut *self.connection).await?;
        let document = &revision.document;
        if !input_valid(&document.company_id, &document.id, document.version)
            || !bounded(&revision.created_by, 180)
            || !(1..=MAX_SAFE).contains(&revision.created_at)
            || approved_fields.len() > MAX_APPROVED_FIELDS
        {
            return Err(invalid("Provide a bounded immutable workspace document revision.").into());
        }
        Self::require_persisted_principal(
            &mut *self.connection,
            &document.company_id,
            &revision.created_by,
            revision.created_at,
        )
        .await?;
        Self::lock_workspace(&mut *self.connection, &document.company_id, &document.id).await?;
        let menu = Self::menu_for_document(&mut *self.connection, document).await?;
        let fields = approved(approved_fields);
        menu.validate_approved(&fields)
            .map_err(WorkspaceRevisionError::from)?;
        document
            .validate_for_version(&menu, &fields, document.version)
            .map_err(WorkspaceRevisionError::from)?;
        let document_json = serialized(document)?;
        let inserted = sqlx::query(
            "INSERT INTO public.workspace_document_revisions(company_id,workspace_id,menu_id,version,state,content_hash,document_json,created_by,created_at) VALUES ($1,$2,$3,$4,$5,$6,$7::jsonb,$8,$9) ON CONFLICT(company_id,workspace_id,version) DO NOTHING",
        )
        .bind(&document.company_id)
        .bind(&document.id)
        .bind(&document.menu_id)
        .bind(document.version)
        .bind(document.state.as_str())
        .bind(document.content_hash())
        .bind(document_json)
        .bind(&revision.created_by)
        .bind(revision.created_at)
        .execute(&mut *self.connection)
        .await?;
        if inserted.rows_affected() == 1 {
            return Ok(WorkspaceRevisionInsert::Inserted);
        }
        let existing = Self::revision_row(
            &mut *self.connection,
            &document.company_id,
            &document.id,
            document.version,
        )
        .await?
        .ok_or_else(|| stored_invalid())?;
        if existing.document == *document
            && existing.created_by == revision.created_by
            && existing.created_at == revision.created_at
        {
            Ok(WorkspaceRevisionInsert::Replayed)
        } else {
            Err(conflict(
                "WORKSPACE_REVISION_CONFLICT",
                "A different workspace document revision already exists at this version.",
            )
            .into())
        }
    }

    pub async fn revision(
        &mut self,
        company_id: &str,
        workspace_id: &str,
        version: i64,
    ) -> Result<Option<WorkspaceRevisionRecord>, WorkspaceRevisionError> {
        Self::require_transaction(&mut *self.connection).await?;
        if !input_valid(company_id, workspace_id, version) {
            return Err(invalid("Provide a bounded workspace document revision read.").into());
        }
        Self::revision_row(&mut *self.connection, company_id, workspace_id, version).await
    }

    pub async fn revision_by_menu_version(
        &mut self,
        company_id: &str,
        menu_id: &str,
        version: i64,
    ) -> Result<Option<WorkspaceRevisionRecord>, WorkspaceRevisionError> {
        Self::require_transaction(&mut *self.connection).await?;
        if !bounded(company_id, 180) || !bounded(menu_id, 180) || !(1..=MAX_SAFE).contains(&version)
        {
            return Err(invalid("Provide a bounded workspace document revision read.").into());
        }
        let rows = sqlx::query(
            "SELECT company_id,workspace_id,menu_id,version,state,content_hash,document_json,created_by,created_at FROM public.workspace_document_revisions WHERE company_id=$1 AND menu_id=$2 AND version=$3 ORDER BY workspace_id LIMIT 2",
        )
        .bind(company_id)
        .bind(menu_id)
        .bind(version)
        .fetch_all(&mut *self.connection)
        .await?;
        if rows.len() > 1 {
            return Err(conflict(
                "WORKSPACE_REVISION_AMBIGUOUS",
                "More than one workspace document revision exists for this menu version; read it by workspace.",
            )
            .into());
        }
        match rows.into_iter().next() {
            Some(row) => {
                let workspace_id: String = row.try_get("workspace_id")?;
                let record = stored_document(&row, company_id, &workspace_id)?;
                if record.document.menu_id != menu_id {
                    return Err(stored_invalid().into());
                }
                Ok(Some(record))
            }
            None => Ok(None),
        }
    }

    pub async fn active(
        &mut self,
        company_id: &str,
        workspace_id: &str,
    ) -> Result<Option<WorkspaceActivePointer>, WorkspaceRevisionError> {
        Self::require_transaction(&mut *self.connection).await?;
        if !bounded(company_id, 180) || !bounded(workspace_id, 180) {
            return Err(invalid("Provide a bounded workspace document active read.").into());
        }
        let row = sqlx::query(
            "SELECT company_id,workspace_id,menu_id,version,pointer_version,created_at,updated_at FROM public.workspace_document_active WHERE company_id=$1 AND workspace_id=$2",
        )
        .bind(company_id)
        .bind(workspace_id)
        .fetch_optional(&mut *self.connection)
        .await?;
        match row {
            Some(row) => Self::pointer_row(&row, company_id, workspace_id).map(Some),
            None => Ok(None),
        }
    }

    pub async fn active_revision(
        &mut self,
        company_id: &str,
        workspace_id: &str,
    ) -> Result<Option<WorkspaceRevisionRecord>, WorkspaceRevisionError> {
        let pointer = self.active(company_id, workspace_id).await?;
        let Some(pointer) = pointer else {
            return Ok(None);
        };
        match Self::revision_row(
            &mut *self.connection,
            company_id,
            workspace_id,
            pointer.version,
        )
        .await?
        {
            Some(record)
                if record.document.company_id == pointer.company_id
                    && record.document.id == pointer.workspace_id
                    && record.document.menu_id == pointer.menu_id
                    && record.document.version == pointer.version =>
            {
                Ok(Some(record))
            }
            _ => Err(stored_invalid().into()),
        }
    }

    pub async fn active_by_menu(
        &mut self,
        company_id: &str,
        menu_id: &str,
    ) -> Result<Option<WorkspaceRevisionRecord>, WorkspaceRevisionError> {
        Self::require_transaction(&mut *self.connection).await?;
        if !bounded(company_id, 180) || !bounded(menu_id, 180) {
            return Err(invalid("Provide a bounded workspace document active read.").into());
        }
        let rows = sqlx::query(
            "SELECT r.company_id,r.workspace_id,r.menu_id,r.version,r.state,r.content_hash,r.document_json,r.created_by,r.created_at FROM public.workspace_document_active a JOIN public.workspace_document_revisions r ON r.company_id=a.company_id AND r.workspace_id=a.workspace_id AND r.version=a.version WHERE a.company_id=$1 AND a.menu_id=$2 ORDER BY a.workspace_id LIMIT 2",
        )
        .bind(company_id)
        .bind(menu_id)
        .fetch_all(&mut *self.connection)
        .await?;
        if rows.len() > 1 {
            return Err(conflict(
                "WORKSPACE_REVISION_AMBIGUOUS",
                "More than one active workspace document exists for this menu; read it by workspace.",
            )
            .into());
        }
        match rows.into_iter().next() {
            Some(row) => {
                let workspace_id: String = row.try_get("workspace_id")?;
                let record = stored_document(&row, company_id, &workspace_id)?;
                if record.document.menu_id != menu_id {
                    return Err(stored_invalid().into());
                }
                Ok(Some(record))
            }
            None => Ok(None),
        }
    }

    async fn locked_pointer(
        connection: &mut PgConnection,
        company_id: &str,
        workspace_id: &str,
    ) -> Result<Option<WorkspaceActivePointer>, WorkspaceRevisionError> {
        let row = sqlx::query(
            "SELECT company_id,workspace_id,menu_id,version,pointer_version,created_at,updated_at FROM public.workspace_document_active WHERE company_id=$1 AND workspace_id=$2 FOR UPDATE",
        )
        .bind(company_id)
        .bind(workspace_id)
        .fetch_optional(&mut *connection)
        .await?;
        match row {
            Some(row) => Self::pointer_row(&row, company_id, workspace_id).map(Some),
            None => Ok(None),
        }
    }

    fn require_actor(decision: &WorkspaceDecision) -> Result<String, WorkspaceRevisionError> {
        decision
            .actor_id
            .as_deref()
            .map(str::trim)
            .filter(|actor| !actor.is_empty() && actor.chars().count() <= 180)
            .map(str::to_owned)
            .ok_or_else(|| invalid("Provide the workspace publication actor.").into())
    }

    fn require_authorized(
        assessment: &crate::domain::workspace_impact::WorkspaceImpactAssessment,
        organization_allowed: bool,
        role_allowed: &dyn Fn(&str) -> bool,
    ) -> Result<(), WorkspaceRevisionError> {
        if assessment.level == MenuImpactLevel::High {
            return Err(conflict(
                "WORKSPACE_REVISION_HIGH_IMPACT",
                "A high-impact workspace revision cannot be published.",
            )
            .into());
        }
        for route in &assessment.routes {
            match route.kind {
                ApprovalRouteKind::Organization => {
                    if !organization_allowed {
                        return Err(forbidden(
                            "This workspace revision requires organization approval.",
                        )
                        .into());
                    }
                }
                ApprovalRouteKind::Role => {
                    let allowed = route.role.as_deref().is_some_and(|role| role_allowed(role));
                    if !allowed {
                        return Err(forbidden(
                            "This workspace revision requires an authorized role approval.",
                        )
                        .into());
                    }
                }
            }
        }
        Ok(())
    }

    fn grant_requirements(assessment: &WorkspaceImpactAssessment) -> (bool, Vec<String>) {
        let requires_organization = assessment
            .routes
            .iter()
            .any(|route| route.kind == ApprovalRouteKind::Organization);
        let required_roles: Vec<String> = assessment
            .routes
            .iter()
            .filter_map(|route| match route.kind {
                ApprovalRouteKind::Role => route.role.clone(),
                ApprovalRouteKind::Organization => None,
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        (requires_organization, required_roles)
    }

    fn require_matching_actor(
        request: &WorkspacePublishRequest,
        decision_actor: &str,
    ) -> Result<(), WorkspaceRevisionError> {
        if request.actor_id.trim() != decision_actor {
            return Err(forbidden(
                "The recorded workspace decision does not belong to the publishing principal.",
            )
            .into());
        }
        Ok(())
    }

    fn require_distinct_author(
        actor_id: &str,
        created_by: &str,
    ) -> Result<(), WorkspaceRevisionError> {
        if actor_id.trim() == created_by.trim() {
            return Err(forbidden("The author of a workspace revision cannot publish it.").into());
        }
        Ok(())
    }

    async fn principal_active(
        connection: &mut PgConnection,
        company_id: &str,
        actor_id: &str,
        now: i64,
    ) -> Result<bool, WorkspaceRevisionError> {
        let found: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.iam_members m WHERE m.company_id=$1 AND m.user_id=$2 AND m.status='active') \
             AND EXISTS(SELECT 1 FROM public.assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
             AND public.iam_assignment_active(a.id,$3) AND public.iam_principal_active($2,$1,$3))",
        )
        .bind(company_id)
        .bind(actor_id)
        .bind(now)
        .fetch_one(&mut *connection)
        .await?;
        Ok(found)
    }

    async fn require_persisted_principal(
        connection: &mut PgConnection,
        company_id: &str,
        actor_id: &str,
        now: i64,
    ) -> Result<(), WorkspaceRevisionError> {
        if !Self::principal_active(connection, company_id, actor_id, now).await? {
            return Err(forbidden(
                "The workspace principal is not an active member of this company.",
            )
            .into());
        }
        Ok(())
    }

    async fn actor_has_permission(
        connection: &mut PgConnection,
        company_id: &str,
        actor_id: &str,
        now: i64,
        permission: &str,
    ) -> Result<bool, WorkspaceRevisionError> {
        let found: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
             AND public.iam_assignment_active(a.id,$3) AND public.iam_principal_active($2,$1,$3) \
             AND public.iam_role_allows(a.role,$1,$4))",
        )
        .bind(company_id)
        .bind(actor_id)
        .bind(now)
        .bind(permission)
        .fetch_one(&mut *connection)
        .await?;
        Ok(found)
    }

    async fn require_persisted_authorized(
        connection: &mut PgConnection,
        assessment: &crate::domain::workspace_impact::WorkspaceImpactAssessment,
        company_id: &str,
        actor_id: &str,
        now: i64,
    ) -> Result<(), WorkspaceRevisionError> {
        Self::require_persisted_principal(connection, company_id, actor_id, now).await?;
        if assessment.level == MenuImpactLevel::High {
            return Self::require_authorized(assessment, false, &|_| false);
        }
        let organization_allowed = if assessment
            .routes
            .iter()
            .any(|route| route.kind == ApprovalRouteKind::Organization)
        {
            Self::actor_has_permission(
                connection,
                company_id,
                actor_id,
                now,
                ORGANIZATION_PERMISSION,
            )
            .await?
        } else {
            false
        };
        let mut role_permissions: Vec<(String, bool)> = Vec::new();
        for route in &assessment.routes {
            if route.kind == ApprovalRouteKind::Role
                && let Some(role) = route.role.as_deref()
                && !role_permissions.iter().any(|(known, _)| known == role)
            {
                let allowed =
                    Self::actor_has_permission(connection, company_id, actor_id, now, role).await?;
                role_permissions.push((role.to_owned(), allowed));
            }
        }
        Self::require_authorized(assessment, organization_allowed, &|role| {
            role_permissions
                .iter()
                .any(|(known, allowed)| known == role && *allowed)
        })
    }

    pub async fn publish(
        &mut self,
        request: &WorkspacePublishRequest,
    ) -> Result<WorkspaceImpactDecision, WorkspaceRevisionError> {
        self.activate(Direction::Publish, request).await
    }

    pub async fn rollback(
        &mut self,
        request: &WorkspacePublishRequest,
    ) -> Result<WorkspaceImpactDecision, WorkspaceRevisionError> {
        self.activate(Direction::Rollback, request).await
    }

    async fn activate(
        &mut self,
        direction: Direction,
        request: &WorkspacePublishRequest,
    ) -> Result<WorkspaceImpactDecision, WorkspaceRevisionError> {
        Self::require_transaction(&mut *self.connection).await?;
        if !input_valid(
            &request.company_id,
            &request.workspace_id,
            request.candidate_version,
        ) || !(0..=MAX_SAFE).contains(&request.expected_pointer_version)
            || !(1..=MAX_SAFE).contains(&request.now)
            || request.approved_fields.len() > MAX_APPROVED_FIELDS
            || !bounded(&request.actor_id, 180)
        {
            return Err(invalid("Provide a bounded workspace publication request.").into());
        }
        let decision_actor = Self::require_actor(&request.decision)?;
        Self::require_matching_actor(request, &decision_actor)?;
        Self::lock_workspace(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
        )
        .await?;
        let candidate = Self::revision_row(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
            request.candidate_version,
        )
        .await?
        .ok_or_else(|| {
            not_found(
                "WORKSPACE_REVISION_NOT_FOUND",
                "The workspace document revision does not exist in this scope.",
            )
        })?;
        if candidate.document.state != MenuDefinitionState::Published {
            return Err(conflict(
                "WORKSPACE_REVISION_NOT_PUBLISHED",
                "Publish only a published-state workspace document revision.",
            )
            .into());
        }
        let pointer = Self::locked_pointer(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
        )
        .await?;
        let baseline = match &pointer {
            Some(pointer) => Some(
                Self::revision_row(
                    &mut *self.connection,
                    &request.company_id,
                    &request.workspace_id,
                    pointer.version,
                )
                .await?
                .ok_or_else(|| stored_invalid())?,
            ),
            None => None,
        };
        require_direction(
            direction,
            candidate.document.version,
            pointer.as_ref().map(|pointer| pointer.version),
        )?;
        let mut menu_ids = vec![candidate.document.menu_id.clone()];
        if let Some(baseline) = &baseline
            && baseline.document.menu_id != candidate.document.menu_id
        {
            menu_ids.push(baseline.document.menu_id.clone());
        }
        menu_ids.sort();
        menu_ids.dedup();
        for menu_id in &menu_ids {
            Self::lock_menu(&mut *self.connection, &request.company_id, menu_id).await?;
        }
        let fields = approved(&request.approved_fields);
        let candidate_published = Self::published_menu(
            &mut *self.connection,
            &request.company_id,
            &candidate.document.menu_id,
        )
        .await?
        .ok_or_else(|| {
            not_found(
                "WORKSPACE_REVISION_MENU_NOT_FOUND",
                "No published supplementary menu exists for this workspace document.",
            )
        })?;
        let draft_menu = Self::pending_menu(
            &mut *self.connection,
            &request.company_id,
            &candidate.document.menu_id,
        )
        .await?
        .unwrap_or_else(|| candidate_published.clone());
        let (baseline_document, published_menu) = match &baseline {
            Some(baseline) => {
                let published = Self::published_menu(
                    &mut *self.connection,
                    &request.company_id,
                    &baseline.document.menu_id,
                )
                .await?
                .ok_or_else(|| {
                    not_found(
                        "WORKSPACE_REVISION_MENU_NOT_FOUND",
                        "No published supplementary menu exists for the active workspace document.",
                    )
                })?;
                (baseline.document.clone(), published)
            }
            None => (candidate.document.clone(), candidate_published.clone()),
        };
        published_menu
            .validate_approved(&fields)
            .map_err(WorkspaceRevisionError::from)?;
        draft_menu
            .validate_approved(&fields)
            .map_err(WorkspaceRevisionError::from)?;
        candidate_published
            .validate_approved(&fields)
            .map_err(WorkspaceRevisionError::from)?;
        baseline_document
            .validate_for_version(&published_menu, &fields, baseline_document.version)
            .map_err(WorkspaceRevisionError::from)?;
        candidate
            .document
            .validate_for_version(&candidate_published, &fields, candidate.document.version)
            .map_err(WorkspaceRevisionError::from)?;
        let assessment = assess_workspace_revision(
            &baseline_document,
            &candidate.document,
            &published_menu,
            &draft_menu,
        )
        .map_err(WorkspaceRevisionError::from)?;
        require_identity(
            request,
            &candidate.document,
            &baseline_document,
            &assessment,
        )?;
        Self::require_distinct_author(&decision_actor, &candidate.created_by)?;
        Self::require_persisted_authorized(
            &mut *self.connection,
            &assessment,
            &request.company_id,
            &decision_actor,
            request.now,
        )
        .await?;
        let applied =
            apply_decision(&assessment, &request.decision).map_err(WorkspaceRevisionError::from)?;
        if applied.decision != MenuHumanDecision::PublishApproved {
            return Err(conflict(
                "WORKSPACE_REVISION_NOT_APPROVED",
                "Publish only a workspace document revision with publish approval.",
            )
            .into());
        }
        let grant_id = format!(
            "{}:{}:{}:{}",
            candidate.document.content_hash(),
            candidate.document.version,
            request.expected_pointer_version,
            request.now
        );
        let (requires_organization, required_roles) = Self::grant_requirements(&assessment);
        let grant = sqlx::query(
            "SELECT public.workspace_document_create_activation_grant($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)",
        )
        .bind(&grant_id)
        .bind(&request.company_id)
        .bind(&request.workspace_id)
        .bind(&candidate.document.menu_id)
        .bind(candidate.document.version)
        .bind(candidate.document.content_hash())
        .bind(baseline_document.version)
        .bind(baseline_document.content_hash())
        .bind(assessment.menu_hash.clone())
        .bind(&decision_actor)
        .bind(request.expected_pointer_version)
        .bind(request.now)
        .bind(request.now + GRANT_TTL_MS)
        .bind(requires_organization)
        .bind(required_roles)
        .execute(&mut *self.connection)
        .await;
        if let Err(error) = grant {
            if error
                .as_database_error()
                .and_then(|db| db.code())
                .as_deref()
                == Some("23514")
            {
                return Err(forbidden(
                    "The workspace publication lacks persisted approval for this principal.",
                )
                .into());
            }
            return Err(error.into());
        }
        let swapped = match &pointer {
            None => {
                if request.expected_pointer_version != 0 {
                    return Err(conflict(
                        "WORKSPACE_REVISION_STALE_POINTER",
                        "The active workspace document pointer changed; reload it and retry.",
                    )
                    .into());
                }
                sqlx::query(
                    "INSERT INTO public.workspace_document_active(company_id,workspace_id,menu_id,version,pointer_version,created_at,updated_at) VALUES ($1,$2,$3,$4,1,$5,$5) ON CONFLICT(company_id,workspace_id) DO NOTHING",
                )
                .bind(&request.company_id)
                .bind(&request.workspace_id)
                .bind(&candidate.document.menu_id)
                .bind(request.candidate_version)
                .bind(request.now)
                .execute(&mut *self.connection)
                .await?
            }
            Some(_) => {
                sqlx::query(
                    "UPDATE public.workspace_document_active SET menu_id=$3,version=$4,pointer_version=pointer_version+1,updated_at=$5 WHERE company_id=$1 AND workspace_id=$2 AND pointer_version=$6 AND updated_at<=$5",
                )
                .bind(&request.company_id)
                .bind(&request.workspace_id)
                .bind(&candidate.document.menu_id)
                .bind(request.candidate_version)
                .bind(request.now)
                .bind(request.expected_pointer_version)
                .execute(&mut *self.connection)
                .await?
            }
        };
        if swapped.rows_affected() != 1 {
            return Err(conflict(
                "WORKSPACE_REVISION_STALE_POINTER",
                "The active workspace document pointer changed; reload it and retry.",
            )
            .into());
        }
        Ok(applied)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::workspace_document::{DocumentNode, PageDocument};
    use crate::domain::workspace_impact::{
        ApprovalRoute, WorkspaceImpactReason, WorkspaceRevisionDiff,
    };
    use std::collections::BTreeMap;

    fn document(version: i64) -> WorkspaceDocument {
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift workspace".to_owned(),
            version,
            state: MenuDefinitionState::Published,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![DocumentNode {
                    id: "node-main".to_owned(),
                    component: "section".to_owned(),
                    field: None,
                    label: None,
                    text: None,
                    props: BTreeMap::new(),
                    children: vec![DocumentNode {
                        id: "node-text".to_owned(),
                        component: "text".to_owned(),
                        field: None,
                        label: None,
                        text: Some("Detail".to_owned()),
                        props: BTreeMap::new(),
                        children: Vec::new(),
                    }],
                }],
            }],
        }
    }

    fn code(error: &WorkspaceRevisionError) -> String {
        match error {
            PgTransactionError::Business(error) => error.code.to_owned(),
            PgTransactionError::Persistence(error) => error.code.to_owned(),
        }
    }

    fn assessment(
        baseline: &WorkspaceDocument,
        candidate: &WorkspaceDocument,
        level: MenuImpactLevel,
        routes: Vec<ApprovalRoute>,
    ) -> WorkspaceImpactAssessment {
        WorkspaceImpactAssessment {
            workspace_id: candidate.id.clone(),
            company_id: candidate.company_id.clone(),
            baseline_version: baseline.version,
            candidate_version: candidate.version,
            baseline_hash: baseline.content_hash(),
            candidate_hash: candidate.content_hash(),
            menu_hash: "menu-hash".to_owned(),
            diff: WorkspaceRevisionDiff {
                workspace_id: candidate.id.clone(),
                company_id: candidate.company_id.clone(),
                baseline_version: baseline.version,
                candidate_version: candidate.version,
                baseline_hash: baseline.content_hash(),
                candidate_hash: candidate.content_hash(),
                structural: false,
                changes: Vec::new(),
            },
            menu: None,
            reasons: Vec::new(),
            level,
            routes,
            requires_reapproval: false,
        }
    }

    fn decision(baseline: &WorkspaceDocument, candidate: &WorkspaceDocument) -> WorkspaceDecision {
        WorkspaceDecision {
            baseline_hash: baseline.content_hash(),
            candidate_hash: candidate.content_hash(),
            menu_hash: "menu-hash".to_owned(),
            baseline_version: baseline.version,
            candidate_version: candidate.version,
            widened_permissions: false,
            decision: MenuHumanDecision::PublishApproved,
            actor_id: Some("editor-1".to_owned()),
        }
    }

    fn request(
        candidate: &WorkspaceDocument,
        decision: WorkspaceDecision,
    ) -> WorkspacePublishRequest {
        WorkspacePublishRequest {
            company_id: candidate.company_id.clone(),
            workspace_id: candidate.id.clone(),
            candidate_version: candidate.version,
            expected_pointer_version: 1,
            decision,
            approved_fields: BTreeSet::new(),
            actor_id: "approver-1".to_owned(),
            now: 1_700_000_100,
        }
    }

    #[test]
    fn serialized_field_names_match_domain_values() {
        let document = document(2);
        let text = serialized(&document).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["id"].as_str(), Some("workspace-shift"));
        assert_eq!(value["companyId"].as_str(), Some("company"));
        assert_eq!(value["menuId"].as_str(), Some("menu-shift-record"));
        assert_eq!(value["state"].as_str(), Some("published"));
        assert_eq!(value["version"].as_i64(), Some(2));
        assert!(value["version"].is_number());
        assert!(value["title"].is_string());
        assert!(value["pages"].is_array());
        assert!(value.get("company_id").is_none());
        assert!(value.get("menu_id").is_none());
        assert_eq!(WorkspaceDocument::parse(&value).unwrap(), document);
    }

    #[test]
    fn direction_denies_backward_publish_and_non_backward_rollback() {
        assert!(require_direction(Direction::Publish, 1, None).is_ok());
        assert!(require_direction(Direction::Publish, 2, Some(1)).is_ok());
        assert!(require_direction(Direction::Publish, 1, Some(1)).is_ok());
        assert_eq!(
            code(&require_direction(Direction::Publish, 1, Some(2)).unwrap_err()),
            "WORKSPACE_REVISION_VERSION_NOT_ADVANCING"
        );
        assert!(require_direction(Direction::Rollback, 1, Some(2)).is_ok());
        assert_eq!(
            code(&require_direction(Direction::Rollback, 2, Some(2)).unwrap_err()),
            "WORKSPACE_REVISION_NOT_A_ROLLBACK"
        );
        assert_eq!(
            code(&require_direction(Direction::Rollback, 3, Some(2)).unwrap_err()),
            "WORKSPACE_REVISION_NOT_A_ROLLBACK"
        );
        assert_eq!(
            code(&require_direction(Direction::Rollback, 1, None).unwrap_err()),
            "WORKSPACE_REVISION_NOT_A_ROLLBACK"
        );
    }

    #[test]
    fn authorization_denies_high_impact_and_unapproved_routes() {
        let baseline = document(1);
        let candidate = document(2);
        let high = assessment(&baseline, &candidate, MenuImpactLevel::High, Vec::new());
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_authorized(&high, true, &|_| true).unwrap_err()
            ),
            "WORKSPACE_REVISION_HIGH_IMPACT"
        );
        let organization = assessment(
            &baseline,
            &candidate,
            MenuImpactLevel::Unknown,
            vec![ApprovalRoute {
                kind: ApprovalRouteKind::Organization,
                role: None,
                reasons: vec![WorkspaceImpactReason::VersionNotAdvancing],
            }],
        );
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_authorized(&organization, false, &|_| false)
                    .unwrap_err()
            ),
            "WORKSPACE_REVISION_NOT_AUTHORIZED"
        );
        assert!(
            <PgWorkspaceRevision<'_>>::require_authorized(&organization, true, &|_| false).is_ok()
        );
        let roled = assessment(
            &baseline,
            &candidate,
            MenuImpactLevel::Medium,
            vec![ApprovalRoute {
                kind: ApprovalRouteKind::Role,
                role: Some("shift.lead".to_owned()),
                reasons: vec![WorkspaceImpactReason::PermissionWidened],
            }],
        );
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_authorized(&roled, true, &|_| false)
                    .unwrap_err()
            ),
            "WORKSPACE_REVISION_NOT_AUTHORIZED"
        );
        assert!(
            <PgWorkspaceRevision<'_>>::require_authorized(&roled, false, &|role| role
                == "shift.lead")
            .is_ok()
        );
    }

    #[test]
    fn actor_binding_and_distinct_author_guards() {
        let candidate = document(2);
        let matching = request(&candidate, decision(&document(1), &candidate));
        assert!(<PgWorkspaceRevision<'_>>::require_matching_actor(&matching, "approver-1").is_ok());
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_matching_actor(&matching, "editor-1")
                    .unwrap_err()
            ),
            "WORKSPACE_REVISION_NOT_AUTHORIZED"
        );
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_distinct_author("editor-1", "editor-1")
                    .unwrap_err()
            ),
            "WORKSPACE_REVISION_NOT_AUTHORIZED"
        );
        assert!(
            <PgWorkspaceRevision<'_>>::require_distinct_author("approver-1", "editor-1").is_ok()
        );
        assert!(!input_valid("company", "workspace-shift", MAX_SAFE + 1));
        assert!(!hash_valid("forged"));
        assert!(hash_valid(&"a".repeat(64)));
    }

    #[test]
    fn grant_requirements_follow_assessment_routes() {
        let baseline = document(1);
        let candidate = document(2);
        let plain = assessment(&baseline, &candidate, MenuImpactLevel::Low, Vec::new());
        assert_eq!(
            <PgWorkspaceRevision<'_>>::grant_requirements(&plain),
            (false, Vec::new())
        );
        let routed = assessment(
            &baseline,
            &candidate,
            MenuImpactLevel::Medium,
            vec![
                ApprovalRoute {
                    kind: ApprovalRouteKind::Organization,
                    role: None,
                    reasons: vec![WorkspaceImpactReason::StructuralChange],
                },
                ApprovalRoute {
                    kind: ApprovalRouteKind::Role,
                    role: Some("auditors".to_owned()),
                    reasons: vec![WorkspaceImpactReason::PermissionWidened],
                },
                ApprovalRoute {
                    kind: ApprovalRouteKind::Role,
                    role: Some("auditors".to_owned()),
                    reasons: vec![WorkspaceImpactReason::PermissionNarrowed],
                },
            ],
        );
        assert_eq!(
            <PgWorkspaceRevision<'_>>::grant_requirements(&routed),
            (true, vec!["auditors".to_owned()])
        );
    }

    #[test]
    fn identity_guard_rejects_scope_version_and_hash_mismatch() {
        let baseline = document(1);
        let candidate = document(2);
        let assessed = assessment(&baseline, &candidate, MenuImpactLevel::Low, Vec::new());
        let req = request(&candidate, decision(&baseline, &candidate));
        assert!(require_identity(&req, &candidate, &baseline, &assessed).is_ok());
        let mut wrong_company = assessed.clone();
        wrong_company.company_id = "other-company".to_owned();
        assert_eq!(
            code(&require_identity(&req, &candidate, &baseline, &wrong_company).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut wrong_version = assessed.clone();
        wrong_version.candidate_version = 3;
        assert_eq!(
            code(&require_identity(&req, &candidate, &baseline, &wrong_version).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut wrong_hash = assessed.clone();
        wrong_hash.candidate_hash = "forged".to_owned();
        assert_eq!(
            code(&require_identity(&req, &candidate, &baseline, &wrong_hash).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut other_request = req.clone();
        other_request.workspace_id = "workspace-other".to_owned();
        assert_eq!(
            code(&require_identity(&other_request, &candidate, &baseline, &assessed).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut other_candidate = candidate.clone();
        other_candidate.version = 3;
        assert_eq!(
            code(&require_identity(&req, &other_candidate, &baseline, &assessed).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
    }
}
