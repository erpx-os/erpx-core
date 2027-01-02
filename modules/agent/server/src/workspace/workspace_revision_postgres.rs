use crate::supplementary_menu::menu_impact::{MenuHumanDecision, MenuImpactLevel};
use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MAX_APPROVED_FIELDS, MenuDefinition, MenuDefinitionState,
};
use crate::workspace::workspace_document::WorkspaceDocument;
use crate::workspace::workspace_impact::{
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

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspacePromoteRequest {
    pub company_id: String,
    pub workspace_id: String,
    pub draft_version: i64,
    pub expected_draft_hash: String,
    pub expected_pointer_version: i64,
    pub decision: WorkspaceDecision,
    pub actor_id: String,
    pub now: i64,
    pub approved_fields: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspacePromoteOutcome {
    pub revision: WorkspaceRevisionRecord,
    pub insert: WorkspaceRevisionInsert,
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

fn approved_fields(
    approved_fields: &BTreeSet<String>,
) -> Result<ApprovedFields, WorkspaceRevisionError> {
    let approved = ApprovedFields::new(approved_fields.iter().cloned());
    if approved.len() != approved_fields.len() {
        return Err(invalid(
            "Provide only approved extension fields for the supplementary workspace document.",
        )
        .into());
    }
    Ok(approved)
}

fn replay_outcome(
    existing: &WorkspaceRevisionRecord,
    revision: &WorkspaceRevisionRecord,
) -> Result<WorkspaceRevisionInsert, WorkspaceRevisionError> {
    if existing.document == revision.document && existing.created_by == revision.created_by {
        return Ok(WorkspaceRevisionInsert::Replayed);
    }
    Err(conflict(
        "WORKSPACE_REVISION_CONFLICT",
        "A different workspace document revision already exists at this version.",
    )
    .into())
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
        || assessment.diff.workspace_id != request.workspace_id
        || assessment.diff.company_id != request.company_id
        || assessment.diff.baseline_version != baseline.version
        || assessment.diff.candidate_version != candidate.version
        || assessment.diff.baseline_hash != baseline.content_hash()
        || assessment.diff.candidate_hash != candidate.content_hash()
    {
        return Err(stored_invalid().into());
    }
    let decision = &request.decision;
    if decision.baseline_version != baseline.version
        || decision.candidate_version != candidate.version
        || decision.baseline_hash != baseline.content_hash()
        || decision.candidate_hash != candidate.content_hash()
        || decision.menu_hash != assessment.menu_hash
        || decision.widened_permissions != assessment.requires_reapproval
    {
        return Err(conflict(
            "WORKSPACE_IMPACT_STALE_DECISION",
            "Re-review the current workspace revision; the recorded decision was made against an earlier revision.",
        )
        .into());
    }
    Ok(())
}

fn require_pointer_baseline(
    pointer: &WorkspaceActivePointer,
    baseline: &WorkspaceRevisionRecord,
) -> Result<(), WorkspaceRevisionError> {
    if pointer.company_id != baseline.document.company_id
        || pointer.workspace_id != baseline.document.id
        || pointer.menu_id != baseline.document.menu_id
        || pointer.version != baseline.document.version
        || baseline.document.state != MenuDefinitionState::Published
    {
        return Err(stored_invalid().into());
    }
    Ok(())
}

fn require_pointer_record(
    pointer: &WorkspaceActivePointer,
    record: &WorkspaceRevisionRecord,
) -> Result<(), WorkspaceRevisionError> {
    if record.document.company_id != pointer.company_id
        || record.document.id != pointer.workspace_id
        || record.document.menu_id != pointer.menu_id
        || record.document.version != pointer.version
    {
        return Err(stored_invalid().into());
    }
    Ok(())
}

fn require_pointer_version(
    pointer_version: Option<i64>,
    expected_pointer_version: i64,
) -> Result<(), WorkspaceRevisionError> {
    let stale = match pointer_version {
        Some(actual) => actual != expected_pointer_version,
        None => expected_pointer_version != 0,
    };
    if stale {
        return Err(conflict(
            "WORKSPACE_REVISION_STALE_POINTER",
            "The active workspace document pointer changed; reload it and retry.",
        )
        .into());
    }
    Ok(())
}

fn require_current(
    direction: Direction,
    pointer: &Option<WorkspaceActivePointer>,
    baseline: &Option<WorkspaceRevisionRecord>,
    expected_pointer_version: i64,
    candidate_version: i64,
) -> Result<(), WorkspaceRevisionError> {
    require_pointer_version(
        pointer.as_ref().map(|pointer| pointer.pointer_version),
        expected_pointer_version,
    )?;
    match (pointer, baseline) {
        (Some(pointer), Some(baseline)) => require_pointer_baseline(pointer, baseline)?,
        (None, None) => {}
        _ => return Err(stored_invalid().into()),
    }
    require_direction(
        direction,
        candidate_version,
        pointer.as_ref().map(|pointer| pointer.version),
    )
}

fn require_expected_revision(
    direction: Direction,
    request: &WorkspacePublishRequest,
    pointer: &Option<WorkspaceActivePointer>,
    baseline: &Option<WorkspaceRevisionRecord>,
    candidate: &WorkspaceRevisionRecord,
    assessment: &WorkspaceImpactAssessment,
) -> Result<(), WorkspaceRevisionError> {
    require_current(
        direction,
        pointer,
        baseline,
        request.expected_pointer_version,
        candidate.document.version,
    )?;
    if candidate.document.company_id != request.company_id
        || candidate.document.id != request.workspace_id
        || baseline.as_ref().is_some_and(|baseline| {
            baseline.document.company_id != request.company_id
                || baseline.document.id != request.workspace_id
        })
    {
        return Err(stored_invalid().into());
    }
    let (baseline_version, baseline_hash) = match baseline {
        Some(baseline) => (
            baseline.document.version,
            baseline.document.content_hash(),
        ),
        None => (
            candidate.document.version,
            candidate.document.content_hash(),
        ),
    };
    let decision = &request.decision;
    if decision.baseline_version != baseline_version
        || decision.baseline_hash != baseline_hash
        || decision.candidate_version != candidate.document.version
        || decision.candidate_hash != candidate.document.content_hash()
        || decision.menu_hash != assessment.menu_hash
        || decision.widened_permissions != assessment.requires_reapproval
        || assessment.workspace_id != candidate.document.id
        || assessment.company_id != candidate.document.company_id
        || assessment.baseline_version != baseline_version
        || assessment.baseline_hash != baseline_hash
        || assessment.candidate_version != candidate.document.version
        || assessment.candidate_hash != candidate.document.content_hash()
        || assessment.diff.workspace_id != candidate.document.id
        || assessment.diff.company_id != candidate.document.company_id
        || assessment.diff.baseline_version != baseline_version
        || assessment.diff.baseline_hash != baseline_hash
        || assessment.diff.candidate_version != candidate.document.version
        || assessment.diff.candidate_hash != candidate.document.content_hash()
    {
        return Err(conflict(
            "WORKSPACE_IMPACT_STALE_DECISION",
            "Re-review the current workspace revision; the recorded decision was made against an earlier revision.",
        )
        .into());
    }
    Ok(())
}

fn promoted_document(document: &WorkspaceDocument, version: i64) -> WorkspaceDocument {
    WorkspaceDocument {
        state: MenuDefinitionState::Published,
        version,
        ..document.clone()
    }
}

fn promote_equivalent(
    draft: &WorkspaceRevisionRecord,
    existing: &WorkspaceRevisionRecord,
) -> bool {
    existing.created_by == draft.created_by
        && existing.document == promoted_document(&draft.document, existing.document.version)
}

fn require_promotable(
    request: &WorkspacePromoteRequest,
    draft: &WorkspaceRevisionRecord,
) -> Result<(), WorkspaceRevisionError> {
    if draft.document.company_id != request.company_id || draft.document.id != request.workspace_id {
        return Err(stored_invalid().into());
    }
    if draft.document.state != MenuDefinitionState::Draft {
        return Err(conflict(
            "WORKSPACE_REVISION_NOT_DRAFT",
            "Promote only a draft workspace document revision.",
        )
        .into());
    }
    if draft.document.content_hash() != request.expected_draft_hash {
        return Err(conflict(
            "WORKSPACE_REVISION_STALE_DRAFT",
            "The workspace document draft changed; reload it and retry.",
        )
        .into());
    }
    Ok(())
}

fn require_not_superseded(
    active_version: Option<i64>,
    draft_version: i64,
) -> Result<(), WorkspaceRevisionError> {
    if active_version.is_some_and(|active| active > draft_version) {
        return Err(conflict(
            "WORKSPACE_REVISION_DRAFT_SUPERSEDED",
            "Promote only a workspace document draft at or ahead of the active revision.",
        )
        .into());
    }
    Ok(())
}

fn require_promotion_not_superseded(
    active_version: Option<i64>,
    draft_version: i64,
    candidate_version: i64,
) -> Result<(), WorkspaceRevisionError> {
    if active_version == Some(candidate_version) {
        return Ok(());
    }
    require_not_superseded(
        active_version,
        draft_version.min(candidate_version),
    )
}

fn require_promotion_current(
    pointer: &Option<WorkspaceActivePointer>,
    baseline: &Option<WorkspaceRevisionRecord>,
    expected_pointer_version: i64,
    draft_version: i64,
    candidate_version: i64,
) -> Result<(), WorkspaceRevisionError> {
    require_current(
        Direction::Publish,
        pointer,
        baseline,
        expected_pointer_version,
        candidate_version,
    )?;
    require_promotion_not_superseded(
        pointer.as_ref().map(|pointer| pointer.version),
        draft_version,
        candidate_version,
    )
}

fn next_promotion_version(max_version: i64) -> Result<i64, WorkspaceRevisionError> {
    if !(0..=MAX_SAFE).contains(&max_version) {
        return Err(stored_invalid().into());
    }
    if max_version == MAX_SAFE {
        return Err(conflict(
            "WORKSPACE_REVISION_VERSION_EXHAUSTED",
            "No further workspace document revision version is available.",
        )
        .into());
    }
    Ok(max_version + 1)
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

    async fn lock_menus(
        connection: &mut PgConnection,
        company_id: &str,
        menus: &[String],
    ) -> Result<(), WorkspaceRevisionError> {
        let mut ids: Vec<&str> = menus.iter().map(String::as_str).collect();
        ids.sort();
        ids.dedup();
        for id in ids {
            Self::lock_menu(connection, company_id, id).await?;
        }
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
        approved: &BTreeSet<String>,
    ) -> Result<WorkspaceRevisionInsert, WorkspaceRevisionError> {
        Self::require_transaction(&mut *self.connection).await?;
        let document = &revision.document;
        if !input_valid(&document.company_id, &document.id, document.version)
            || !bounded(&revision.created_by, 180)
            || !(1..=MAX_SAFE).contains(&revision.created_at)
            || approved.len() > MAX_APPROVED_FIELDS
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
        let fields = approved_fields(approved)?;
        if let Some(existing) = Self::revision_row(
            &mut *self.connection,
            &document.company_id,
            &document.id,
            document.version,
        )
        .await?
        {
            return replay_outcome(&existing, revision);
        }
        let menu = Self::menu_for_document(&mut *self.connection, document).await?;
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
        replay_outcome(&existing, revision)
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
        Self::require_transaction(&mut *self.connection).await?;
        if !bounded(company_id, 180) || !bounded(workspace_id, 180) {
            return Err(invalid("Provide a bounded workspace document active read.").into());
        }
        Self::lock_workspace(&mut *self.connection, company_id, workspace_id).await?;
        let pointer = self.active(company_id, workspace_id).await?;
        let Some(pointer) = pointer else {
            return Ok(None);
        };
        let record = Self::revision_row(
            &mut *self.connection,
            company_id,
            workspace_id,
            pointer.version,
        )
        .await?
        .ok_or_else(|| stored_invalid())?;
        require_pointer_record(&pointer, &record)?;
        Ok(Some(record))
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

    async fn equivalent_published(
        connection: &mut PgConnection,
        draft: &WorkspaceRevisionRecord,
    ) -> Result<Option<WorkspaceRevisionRecord>, WorkspaceRevisionError> {
        let mut before_version: Option<i64> = None;
        loop {
            let rows = sqlx::query(
                "SELECT company_id,workspace_id,menu_id,version,state,content_hash,document_json,created_by,created_at FROM public.workspace_document_revisions WHERE company_id=$1 AND workspace_id=$2 AND state='published' AND created_by=$3 AND menu_id=$4 AND ($5::bigint IS NULL OR version<$5) ORDER BY version DESC LIMIT 128",
            )
            .bind(&draft.document.company_id)
            .bind(&draft.document.id)
            .bind(&draft.created_by)
            .bind(&draft.document.menu_id)
            .bind(before_version)
            .fetch_all(&mut *connection)
            .await?;
            let mut last_version = None;
            for row in &rows {
                let existing = stored_document(
                    row,
                    &draft.document.company_id,
                    &draft.document.id,
                )?;
                if promote_equivalent(draft, &existing) {
                    return Ok(Some(existing));
                }
                last_version = Some(existing.document.version);
            }
            if rows.len() < 128 {
                return Ok(None);
            }
            before_version = last_version;
        }
    }

    async fn max_version(
        connection: &mut PgConnection,
        company_id: &str,
        workspace_id: &str,
    ) -> Result<i64, WorkspaceRevisionError> {
        let max_version: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(version),0) FROM public.workspace_document_revisions WHERE company_id=$1 AND workspace_id=$2",
        )
        .bind(company_id)
        .bind(workspace_id)
        .fetch_one(&mut *connection)
        .await?;
        Ok(max_version)
    }

    async fn publish_candidate(
        connection: &mut PgConnection,
        request: &WorkspacePublishRequest,
    ) -> Result<WorkspaceRevisionRecord, WorkspaceRevisionError> {
        let candidate = Self::revision_row(
            connection,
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
        Ok(candidate)
    }

    async fn pointer_baseline(
        connection: &mut PgConnection,
        request: &WorkspacePublishRequest,
        pointer: &Option<WorkspaceActivePointer>,
    ) -> Result<Option<WorkspaceRevisionRecord>, WorkspaceRevisionError> {
        match pointer {
            Some(pointer) => {
                let baseline = Self::revision_row(
                    connection,
                    &request.company_id,
                    &request.workspace_id,
                    pointer.version,
                )
                .await?
                .ok_or_else(|| stored_invalid())?;
                Ok(Some(baseline))
            }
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
        assessment: &crate::workspace::workspace_impact::WorkspaceImpactAssessment,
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

    fn require_promotion_actor(
        request: &WorkspacePromoteRequest,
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
        assessment: &crate::workspace::workspace_impact::WorkspaceImpactAssessment,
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

    pub async fn promote_draft(
        &mut self,
        request: &WorkspacePromoteRequest,
    ) -> Result<WorkspacePromoteOutcome, WorkspaceRevisionError> {
        Self::require_transaction(&mut *self.connection).await?;
        if !bounded(&request.company_id, 180)
            || !bounded(&request.workspace_id, 180)
            || !(1..=MAX_SAFE).contains(&request.draft_version)
            || !hash_valid(&request.expected_draft_hash)
            || !(0..=MAX_SAFE).contains(&request.expected_pointer_version)
            || !bounded(&request.actor_id, 180)
            || !(1..=MAX_SAFE).contains(&request.now)
            || request.approved_fields.len() > MAX_APPROVED_FIELDS
        {
            return Err(invalid("Provide a bounded workspace document draft promotion.").into());
        }
        let fields = approved_fields(&request.approved_fields)?;
        let decision_actor = Self::require_actor(&request.decision)?;
        Self::require_promotion_actor(request, &decision_actor)?;
        Self::lock_workspace(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
        )
        .await?;
        let draft = Self::revision_row(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
            request.draft_version,
        )
        .await?
        .ok_or_else(|| {
            not_found(
                "WORKSPACE_REVISION_NOT_FOUND",
                "The workspace document revision does not exist in this scope.",
            )
        })?;
        require_promotable(request, &draft)?;
        Self::require_distinct_author(&decision_actor, &draft.created_by)?;
        let pointer = Self::locked_pointer(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
        )
        .await?;
        require_pointer_version(
            pointer.as_ref().map(|pointer| pointer.pointer_version),
            request.expected_pointer_version,
        )?;
        let mut menu_ids = vec![draft.document.menu_id.clone()];
        if let Some(pointer) = &pointer
            && pointer.menu_id != draft.document.menu_id
        {
            menu_ids.push(pointer.menu_id.clone());
        }
        Self::lock_menus(&mut *self.connection, &request.company_id, &menu_ids).await?;
        let draft = Self::revision_row(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
            request.draft_version,
        )
        .await?
        .ok_or_else(|| {
            not_found(
                "WORKSPACE_REVISION_NOT_FOUND",
                "The workspace document revision does not exist in this scope.",
            )
        })?;
        require_promotable(request, &draft)?;
        Self::require_distinct_author(&decision_actor, &draft.created_by)?;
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
        let candidate =
            Self::equivalent_published(&mut *self.connection, &draft).await?;
        let (mut candidate_record, mut insert) = match candidate {
            Some(existing) => (existing, WorkspaceRevisionInsert::Replayed),
            None => {
                let version = next_promotion_version(
                    Self::max_version(
                        &mut *self.connection,
                        &request.company_id,
                        &request.workspace_id,
                    )
                    .await?,
                )?;
                (
                    WorkspaceRevisionRecord {
                        document: promoted_document(&draft.document, version),
                        created_by: draft.created_by.clone(),
                        created_at: request.now,
                    },
                    WorkspaceRevisionInsert::Inserted,
                )
            }
        };
        let candidate_version = candidate_record.document.version;
        require_promotion_current(
            &pointer,
            &baseline,
            request.expected_pointer_version,
            draft.document.version,
            candidate_version,
        )?;
        let published = Self::published_menu(
            &mut *self.connection,
            &request.company_id,
            &candidate_record.document.menu_id,
        )
        .await?
        .ok_or_else(|| {
            not_found(
                "WORKSPACE_REVISION_MENU_NOT_FOUND",
                "No published supplementary menu exists for this workspace document.",
            )
        })?;
        let pending = Self::pending_menu(
            &mut *self.connection,
            &request.company_id,
            &candidate_record.document.menu_id,
        )
        .await?
        .unwrap_or_else(|| published.clone());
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
            None => (candidate_record.document.clone(), published.clone()),
        };
        published_menu
            .validate_approved(&fields)
            .map_err(WorkspaceRevisionError::from)?;
        pending
            .validate_approved(&fields)
            .map_err(WorkspaceRevisionError::from)?;
        published
            .validate_approved(&fields)
            .map_err(WorkspaceRevisionError::from)?;
        draft
            .document
            .validate_for_version(&published, &fields, draft.document.version)
            .map_err(WorkspaceRevisionError::from)?;
        baseline_document
            .validate_for_version(&published_menu, &fields, baseline_document.version)
            .map_err(WorkspaceRevisionError::from)?;
        candidate_record
            .document
            .validate_for_version(&published, &fields, candidate_version)
            .map_err(WorkspaceRevisionError::from)?;
        let assessment = assess_workspace_revision(
            &baseline_document,
            &candidate_record.document,
            &published_menu,
            &pending,
        )
        .map_err(WorkspaceRevisionError::from)?;
        let publish_request = WorkspacePublishRequest {
            company_id: request.company_id.clone(),
            workspace_id: request.workspace_id.clone(),
            candidate_version,
            expected_pointer_version: request.expected_pointer_version,
            decision: request.decision.clone(),
            approved_fields: request.approved_fields.clone(),
            actor_id: request.actor_id.clone(),
            now: request.now,
        };
        require_identity(
            &publish_request,
            &candidate_record.document,
            &baseline_document,
            &assessment,
        )?;
        Self::require_distinct_author(&decision_actor, &candidate_record.created_by)?;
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
        require_promotion_current(
            &pointer,
            &baseline,
            request.expected_pointer_version,
            draft.document.version,
            candidate_version,
        )?;
        let draft = Self::revision_row(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
            request.draft_version,
        )
        .await?
        .ok_or_else(|| {
            not_found(
                "WORKSPACE_REVISION_NOT_FOUND",
                "The workspace document revision does not exist in this scope.",
            )
        })?;
        require_promotable(request, &draft)?;
        if insert == WorkspaceRevisionInsert::Inserted {
            let document_json = serialized(&candidate_record.document)?;
            let inserted = sqlx::query(
                "INSERT INTO public.workspace_document_revisions(company_id,workspace_id,menu_id,version,state,content_hash,document_json,created_by,created_at) VALUES ($1,$2,$3,$4,$5,$6,$7::jsonb,$8,$9) ON CONFLICT(company_id,workspace_id,version) DO NOTHING",
            )
            .bind(&candidate_record.document.company_id)
            .bind(&candidate_record.document.id)
            .bind(&candidate_record.document.menu_id)
            .bind(candidate_version)
            .bind(candidate_record.document.state.as_str())
            .bind(candidate_record.document.content_hash())
            .bind(document_json)
            .bind(&candidate_record.created_by)
            .bind(candidate_record.created_at)
            .execute(&mut *self.connection)
            .await?;
            if inserted.rows_affected() == 0 {
                let existing = Self::revision_row(
                    &mut *self.connection,
                    &request.company_id,
                    &request.workspace_id,
                    candidate_version,
                )
                .await?
                .ok_or_else(|| stored_invalid())?;
                replay_outcome(&existing, &candidate_record)?;
                candidate_record = existing;
                insert = WorkspaceRevisionInsert::Replayed;
            }
        }
        self.activate(Direction::Publish, &publish_request).await?;
        Ok(WorkspacePromoteOutcome {
            revision: candidate_record,
            insert,
        })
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
        let candidate = Self::publish_candidate(&mut *self.connection, request).await?;
        let pointer = Self::locked_pointer(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
        )
        .await?;
        let baseline = Self::pointer_baseline(&mut *self.connection, request, &pointer).await?;
        require_current(
            direction,
            &pointer,
            &baseline,
            request.expected_pointer_version,
            candidate.document.version,
        )?;
        let mut menu_ids = vec![candidate.document.menu_id.clone()];
        if let Some(baseline) = &baseline
            && baseline.document.menu_id != candidate.document.menu_id
        {
            menu_ids.push(baseline.document.menu_id.clone());
        }
        Self::lock_menus(&mut *self.connection, &request.company_id, &menu_ids).await?;
        let candidate = Self::publish_candidate(&mut *self.connection, request).await?;
        let pointer = Self::locked_pointer(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
        )
        .await?;
        let baseline = Self::pointer_baseline(&mut *self.connection, request, &pointer).await?;
        require_current(
            direction,
            &pointer,
            &baseline,
            request.expected_pointer_version,
            candidate.document.version,
        )?;
        let fields = approved_fields(&request.approved_fields)?;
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
        let pointer = Self::locked_pointer(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
        )
        .await?;
        let baseline = Self::pointer_baseline(&mut *self.connection, request, &pointer).await?;
        let mut menu_ids = vec![candidate.document.menu_id.clone()];
        if let Some(baseline) = &baseline
            && baseline.document.menu_id != candidate.document.menu_id
        {
            menu_ids.push(baseline.document.menu_id.clone());
        }
        Self::lock_menus(&mut *self.connection, &request.company_id, &menu_ids).await?;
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
        let assessment = assess_workspace_revision(
            &baseline_document,
            &candidate.document,
            &published_menu,
            &draft_menu,
        )
        .map_err(WorkspaceRevisionError::from)?;
        require_expected_revision(
            direction,
            request,
            &pointer,
            &baseline,
            &candidate,
            &assessment,
        )?;
        require_identity(request, &candidate.document, &baseline_document, &assessment)?;
        let applied =
            apply_decision(&assessment, &request.decision).map_err(WorkspaceRevisionError::from)?;
        let (checked_baseline_version, checked_baseline_hash) = match &baseline {
            Some(baseline) => (
                baseline.document.version,
                baseline.document.content_hash(),
            ),
            None => (
                candidate.document.version,
                candidate.document.content_hash(),
            ),
        };
        let checked_baseline_menu = match &baseline {
            Some(baseline) => baseline.document.menu_id.clone(),
            None => candidate.document.menu_id.clone(),
        };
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
        .bind(checked_baseline_version)
        .bind(checked_baseline_hash)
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
        let pointer = Self::locked_pointer(
            &mut *self.connection,
            &request.company_id,
            &request.workspace_id,
        )
        .await?;
        let baseline = Self::pointer_baseline(&mut *self.connection, request, &pointer).await?;
        require_expected_revision(
            direction,
            request,
            &pointer,
            &baseline,
            &candidate,
            &assessment,
        )?;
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
                    "UPDATE public.workspace_document_active SET menu_id=$3,version=$4,pointer_version=pointer_version+1,updated_at=$5 WHERE company_id=$1 AND workspace_id=$2 AND pointer_version=$6 AND updated_at<=$5 AND version=$7 AND menu_id=$8",
                )
                .bind(&request.company_id)
                .bind(&request.workspace_id)
                .bind(&candidate.document.menu_id)
                .bind(request.candidate_version)
                .bind(request.now)
                .bind(request.expected_pointer_version)
                .bind(checked_baseline_version)
                .bind(&checked_baseline_menu)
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
    use crate::supplementary_menu::domain_supplementary_menu::{MenuField, MenuFieldKind, MenuStorageBinding};
    use crate::workspace::workspace_document::{DocumentNode, PageDocument};
    use crate::workspace::workspace_impact::{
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
        let mut forged_diff = assessed.clone();
        forged_diff.diff.workspace_id = "workspace-other".to_owned();
        assert_eq!(
            code(&require_identity(&req, &candidate, &baseline, &forged_diff).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut forged_diff = assessed.clone();
        forged_diff.diff.company_id = "other-company".to_owned();
        assert_eq!(
            code(&require_identity(&req, &candidate, &baseline, &forged_diff).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut forged_diff = assessed.clone();
        forged_diff.diff.candidate_version = 3;
        assert_eq!(
            code(&require_identity(&req, &candidate, &baseline, &forged_diff).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut forged_diff = assessed.clone();
        forged_diff.diff.baseline_hash = "forged".to_owned();
        assert_eq!(
            code(&require_identity(&req, &candidate, &baseline, &forged_diff).unwrap_err()),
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

    #[test]
    fn approved_fields_reject_forged_entries() {
        let trusted: BTreeSet<String> = ["shift.hours".to_owned(), "shift.note".to_owned()]
            .into_iter()
            .collect();
        assert!(approved_fields(&trusted).is_ok());
        assert!(approved_fields(&BTreeSet::new()).is_ok());
        for forged in [
            "core.shift",
            "core_shift",
            "shift..note",
            "Shift.note",
            "-shift",
            "",
        ] {
            let mut entries = trusted.clone();
            entries.insert(forged.to_owned());
            assert_eq!(
                code(&approved_fields(&entries).unwrap_err()),
                "WORKSPACE_REVISION_INPUT_INVALID",
                "{forged}"
            );
        }
    }

    #[test]
    fn pointer_guards_reject_stale_pointer_and_inconsistent_baseline() {
        assert!(require_pointer_version(None, 0).is_ok());
        assert!(require_pointer_version(Some(2), 2).is_ok());
        assert_eq!(
            code(&require_pointer_version(Some(2), 1).unwrap_err()),
            "WORKSPACE_REVISION_STALE_POINTER"
        );
        assert_eq!(
            code(&require_pointer_version(None, 1).unwrap_err()),
            "WORKSPACE_REVISION_STALE_POINTER"
        );
        let baseline = WorkspaceRevisionRecord {
            document: document(1),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        let pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 1,
            pointer_version: 1,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        assert!(require_pointer_baseline(&pointer, &baseline).is_ok());
        let mut wrong_menu = pointer.clone();
        wrong_menu.menu_id = "menu-other".to_owned();
        assert_eq!(
            code(&require_pointer_baseline(&wrong_menu, &baseline).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut wrong_version = pointer.clone();
        wrong_version.version = 2;
        assert_eq!(
            code(&require_pointer_baseline(&wrong_version, &baseline).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut draft_baseline = baseline.clone();
        draft_baseline.document.state = MenuDefinitionState::Draft;
        assert_eq!(
            code(&require_pointer_baseline(&pointer, &draft_baseline).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut wrong_company = pointer.clone();
        wrong_company.company_id = "other-company".to_owned();
        assert_eq!(
            code(&require_pointer_baseline(&wrong_company, &baseline).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut wrong_workspace = pointer.clone();
        wrong_workspace.workspace_id = "workspace-other".to_owned();
        assert_eq!(
            code(&require_pointer_baseline(&wrong_workspace, &baseline).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
    }

    #[test]
    fn active_record_guard_rejects_skewed_pointer_pair() {
        let pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 2,
            pointer_version: 4,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        let current = WorkspaceRevisionRecord {
            document: document(2),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        assert!(require_pointer_record(&pointer, &current).is_ok());
        let stale = WorkspaceRevisionRecord {
            document: document(1),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        assert_eq!(
            code(&require_pointer_record(&pointer, &stale).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut wrong_menu = current.clone();
        wrong_menu.document.menu_id = "menu-other".to_owned();
        assert_eq!(
            code(&require_pointer_record(&pointer, &wrong_menu).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut wrong_workspace = current.clone();
        wrong_workspace.document.id = "workspace-other".to_owned();
        assert_eq!(
            code(&require_pointer_record(&pointer, &wrong_workspace).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut wrong_company = current.clone();
        wrong_company.document.company_id = "other-company".to_owned();
        assert_eq!(
            code(&require_pointer_record(&pointer, &wrong_company).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
    }

    #[test]
    fn active_record_guard_rejects_pre_rollback_record() {
        let pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 1,
            pointer_version: 5,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        let target = WorkspaceRevisionRecord {
            document: document(1),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        assert!(require_pointer_record(&pointer, &target).is_ok());
        let current = WorkspaceRevisionRecord {
            document: document(2),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        assert_eq!(
            code(&require_pointer_record(&pointer, &current).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
    }

    #[test]
    fn replay_outcome_replays_identical_revision_only() {
        let record = WorkspaceRevisionRecord {
            document: document(1),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        assert_eq!(
            replay_outcome(&record, &record).unwrap(),
            WorkspaceRevisionInsert::Replayed
        );
        let mut changed = record.clone();
        changed.document.title = "Other title".to_owned();
        assert_eq!(
            code(&replay_outcome(&record, &changed).unwrap_err()),
            "WORKSPACE_REVISION_CONFLICT"
        );
        let mut other_actor = record.clone();
        other_actor.created_by = "editor-2".to_owned();
        assert_eq!(
            code(&replay_outcome(&record, &other_actor).unwrap_err()),
            "WORKSPACE_REVISION_CONFLICT"
        );
    }

    #[test]
    fn replay_gate_rejects_forged_approved_fields_before_replay() {
        let record = WorkspaceRevisionRecord {
            document: document(1),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        assert_eq!(
            replay_outcome(&record, &record).unwrap(),
            WorkspaceRevisionInsert::Replayed
        );
        let forged: BTreeSet<String> = ["core.shift".to_owned()].into_iter().collect();
        assert_eq!(
            code(&approved_fields(&forged).unwrap_err()),
            "WORKSPACE_REVISION_INPUT_INVALID"
        );
    }

    #[test]
    fn concurrent_publication_and_review_stale_reviewed_decision() {
        let baseline = document(1);
        let candidate = document(2);
        let reviewed = assessment(&baseline, &candidate, MenuImpactLevel::Low, Vec::new());
        let decision = decision(&baseline, &candidate);
        assert!(apply_decision(&reviewed, &decision).is_ok());
        let current_pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 1,
            pointer_version: 1,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        let current_baseline = WorkspaceRevisionRecord {
            document: baseline.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        assert!(
            require_current(
                Direction::Publish,
                &Some(current_pointer.clone()),
                &Some(current_baseline),
                1,
                candidate.version,
            )
            .is_ok()
        );
        let mut advanced_pointer = current_pointer;
        advanced_pointer.version = 2;
        advanced_pointer.pointer_version = 2;
        let advanced_baseline = WorkspaceRevisionRecord {
            document: candidate.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        assert_eq!(
            code(
                &require_current(
                    Direction::Publish,
                    &Some(advanced_pointer),
                    &Some(advanced_baseline),
                    1,
                    candidate.version,
                )
                .unwrap_err()
            ),
            "WORKSPACE_REVISION_STALE_POINTER"
        );
        let mut reviewed_again = reviewed;
        reviewed_again.menu_hash = "menu-hash-after-review".to_owned();
        assert_eq!(
            apply_decision(&reviewed_again, &decision).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    fn acl_menu(
        id: &str,
        version: i64,
        state: MenuDefinitionState,
        audience: Vec<String>,
    ) -> MenuDefinition {
        MenuDefinition {
            id: id.to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version,
            state,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                MenuField {
                    name: "note".to_owned(),
                    label: "Note".to_owned(),
                    kind: MenuFieldKind::Text,
                    required: false,
                    validation: None,
                    default: None,
                    audience,
                    read_audience: Vec::new(),
                    export_audience: Vec::new(),
                    extension_field: "shift.note".to_owned(),
                },
                MenuField {
                    name: "hours".to_owned(),
                    label: "Hours".to_owned(),
                    kind: MenuFieldKind::Number,
                    required: false,
                    validation: None,
                    default: None,
                    audience: Vec::new(),
                    read_audience: Vec::new(),
                    export_audience: Vec::new(),
                    extension_field: "shift.hours".to_owned(),
                },
            ],
        }
    }

    #[test]
    fn rollback_to_changed_acl_version_enforces_cas_and_fresh_reapproval() {
        let baseline = document(2);
        let mut candidate = document(1);
        candidate.pages[0].title = "Legacy main".to_owned();
        let stored = candidate.clone();
        let published = acl_menu(
            "menu-shift-record",
            2,
            MenuDefinitionState::Published,
            vec!["managers".to_owned()],
        );
        let wide = acl_menu(
            "menu-shift-record",
            3,
            MenuDefinitionState::Draft,
            vec!["managers".to_owned(), "auditors".to_owned()],
        );
        let rollback =
            assess_workspace_revision(&baseline, &candidate, &published, &wide).unwrap();
        assert_eq!(candidate, stored);
        assert!(rollback.contains(WorkspaceImpactReason::PermissionWidened));
        assert!(rollback.contains(WorkspaceImpactReason::VersionNotAdvancing));
        assert!(rollback.requires_reapproval);
        assert_eq!(
            <PgWorkspaceRevision<'_>>::grant_requirements(&rollback),
            (true, vec!["auditors".to_owned()])
        );
        let pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 2,
            pointer_version: 3,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        let current = WorkspaceRevisionRecord {
            document: baseline.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        assert!(
            require_current(
                Direction::Rollback,
                &Some(pointer.clone()),
                &Some(current.clone()),
                3,
                candidate.version,
            )
            .is_ok()
        );
        assert_eq!(
            code(
                &require_current(
                    Direction::Rollback,
                    &Some(pointer.clone()),
                    &Some(current.clone()),
                    2,
                    candidate.version,
                )
                .unwrap_err()
            ),
            "WORKSPACE_REVISION_STALE_POINTER"
        );
        assert_eq!(
            code(
                &require_current(
                    Direction::Rollback,
                    &Some(pointer),
                    &Some(current),
                    3,
                    baseline.version,
                )
                .unwrap_err()
            ),
            "WORKSPACE_REVISION_NOT_A_ROLLBACK"
        );
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_authorized(&rollback, false, &|_| false)
                    .unwrap_err()
            ),
            "WORKSPACE_REVISION_NOT_AUTHORIZED"
        );
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_authorized(&rollback, true, &|_| false)
                    .unwrap_err()
            ),
            "WORKSPACE_REVISION_NOT_AUTHORIZED"
        );
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_authorized(&rollback, false, &|_| true)
                    .unwrap_err()
            ),
            "WORKSPACE_REVISION_NOT_AUTHORIZED"
        );
        assert!(
            <PgWorkspaceRevision<'_>>::require_authorized(&rollback, true, &|role| role
                == "auditors")
                .is_ok()
        );
        let decision = rollback.decide(
            MenuHumanDecision::PublishApproved,
            Some("approver-1".to_owned()),
        );
        assert!(apply_decision(&rollback, &decision).is_ok());
        let mut forged = decision.clone();
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&rollback, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let req = request(&candidate, decision);
        assert!(<PgWorkspaceRevision<'_>>::require_matching_actor(&req, "approver-1").is_ok());
        let historical = WorkspaceRevisionRecord {
            document: candidate.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        let mut mutated = historical.clone();
        mutated.document.pages[0].title = "Forged main".to_owned();
        assert_eq!(
            code(&replay_outcome(&historical, &mutated).unwrap_err()),
            "WORKSPACE_REVISION_CONFLICT"
        );
    }

    #[test]
    fn rollback_rebinding_changed_acl_menu_requires_organization_reapproval() {
        let baseline = document(2);
        let mut candidate = document(1);
        candidate.menu_id = "menu-wide-record".to_owned();
        let published = acl_menu(
            "menu-shift-record",
            2,
            MenuDefinitionState::Published,
            vec!["managers".to_owned()],
        );
        let wide = acl_menu(
            "menu-wide-record",
            1,
            MenuDefinitionState::Published,
            vec!["managers".to_owned(), "auditors".to_owned()],
        );
        let rollback =
            assess_workspace_revision(&baseline, &candidate, &published, &wide).unwrap();
        assert!(rollback.contains(WorkspaceImpactReason::MenuRebound));
        assert!(rollback.requires_reapproval);
        assert_eq!(
            <PgWorkspaceRevision<'_>>::grant_requirements(&rollback),
            (true, Vec::new())
        );
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_authorized(&rollback, false, &|_| true)
                    .unwrap_err()
            ),
            "WORKSPACE_REVISION_NOT_AUTHORIZED"
        );
        assert!(
            <PgWorkspaceRevision<'_>>::require_authorized(&rollback, true, &|_| false).is_ok()
        );
        let decision = rollback.decide(
            MenuHumanDecision::PublishApproved,
            Some("approver-1".to_owned()),
        );
        assert!(apply_decision(&rollback, &decision).is_ok());
    }

    #[test]
    fn decision_binding_rejects_stale_or_forged_decision_fields() {
        let baseline = document(1);
        let candidate = document(2);
        let assessed = assessment(&baseline, &candidate, MenuImpactLevel::Low, Vec::new());
        let req = request(&candidate, decision(&baseline, &candidate));
        assert!(require_identity(&req, &candidate, &baseline, &assessed).is_ok());
        let mut forged_hash = req.clone();
        forged_hash.decision.candidate_hash = "forged".to_owned();
        assert_eq!(
            code(
                &require_identity(&forged_hash, &candidate, &baseline, &assessed).unwrap_err()
            ),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged_baseline = req.clone();
        forged_baseline.decision.baseline_hash = "forged".to_owned();
        assert_eq!(
            code(
                &require_identity(&forged_baseline, &candidate, &baseline, &assessed)
                    .unwrap_err()
            ),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged_menu = req.clone();
        forged_menu.decision.menu_hash = "menu-hash-after-edit".to_owned();
        assert_eq!(
            code(&require_identity(&forged_menu, &candidate, &baseline, &assessed).unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged_version = req.clone();
        forged_version.decision.candidate_version = 3;
        assert_eq!(
            code(
                &require_identity(&forged_version, &candidate, &baseline, &assessed).unwrap_err()
            ),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged_baseline_version = req.clone();
        forged_baseline_version.decision.baseline_version = 2;
        assert_eq!(
            code(
                &require_identity(
                    &forged_baseline_version,
                    &candidate,
                    &baseline,
                    &assessed
                )
                .unwrap_err()
            ),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged_widened = req.clone();
        forged_widened.decision.widened_permissions = true;
        assert_eq!(
            code(
                &require_identity(&forged_widened, &candidate, &baseline, &assessed).unwrap_err()
            ),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut reapproval = assessed.clone();
        reapproval.requires_reapproval = true;
        assert_eq!(
            code(&require_identity(&req, &candidate, &baseline, &reapproval).unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut widened_decision = req.clone();
        widened_decision.decision.widened_permissions = true;
        assert!(require_identity(&widened_decision, &candidate, &baseline, &reapproval).is_ok());
    }

    #[test]
    fn decision_binding_rejects_publish_approval_after_rollback() {
        let current = document(2);
        let target = document(1);
        let assessed = assessment(&current, &target, MenuImpactLevel::Low, Vec::new());
        let stale_publish = decision(&document(1), &document(2));
        let req = request(&target, stale_publish);
        assert_eq!(
            code(&require_identity(&req, &target, &current, &assessed).unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let fresh_rollback = decision(&current, &target);
        let req = request(&target, fresh_rollback);
        assert!(require_identity(&req, &target, &current, &assessed).is_ok());
    }

    #[test]
    fn require_current_rejects_pointer_without_exact_baseline() {
        let baseline = WorkspaceRevisionRecord {
            document: document(1),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        let pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 1,
            pointer_version: 1,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        assert_eq!(
            code(
                &require_current(Direction::Publish, &Some(pointer.clone()), &None, 1, 2)
                    .unwrap_err()
            ),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        assert_eq!(
            code(
                &require_current(Direction::Publish, &None, &Some(baseline), 0, 2).unwrap_err()
            ),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        assert!(require_current(Direction::Publish, &None, &None, 0, 2).is_ok());
        assert!(require_current(
            Direction::Publish,
            &Some(pointer),
            &Some(WorkspaceRevisionRecord {
                document: document(1),
                created_by: "editor-1".to_owned(),
                created_at: 1_700_000_001,
            }),
            1,
            2,
        )
        .is_ok());
    }

    #[test]
    fn stale_actor_rejected_at_publication_guard() {
        let baseline = document(1);
        let candidate = document(2);
        let candidate_record = WorkspaceRevisionRecord {
            document: candidate.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        let baseline_record = WorkspaceRevisionRecord {
            document: baseline.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        let pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 1,
            pointer_version: 1,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        let fresh_assessment =
            assessment(&baseline, &candidate, MenuImpactLevel::Low, Vec::new());
        let first_assessment =
            assessment(&candidate, &candidate, MenuImpactLevel::Low, Vec::new());
        let fresh = request(&candidate, decision(&baseline, &candidate));
        assert!(require_expected_revision(
            Direction::Publish,
            &fresh,
            &Some(pointer.clone()),
            &Some(baseline_record.clone()),
            &candidate_record,
            &fresh_assessment,
        )
        .is_ok());
        let mut forged = fresh.clone();
        forged.decision.candidate_hash = "forged".to_owned();
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &forged,
                &Some(pointer.clone()),
                &Some(baseline_record.clone()),
                &candidate_record,
                &fresh_assessment,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut first = request(&candidate, decision(&candidate, &candidate));
        first.expected_pointer_version = 0;
        assert!(require_expected_revision(
            Direction::Publish,
            &first,
            &None,
            &None,
            &candidate_record,
            &first_assessment,
        )
        .is_ok());
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &fresh,
                &None,
                &None,
                &candidate_record,
                &fresh_assessment,
            )
            .unwrap_err()),
            "WORKSPACE_REVISION_STALE_POINTER"
        );
        let advanced_baseline = document(2);
        let advanced_record = WorkspaceRevisionRecord {
            document: advanced_baseline.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        let next = document(3);
        let next_record = WorkspaceRevisionRecord {
            document: next.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_003,
        };
        let advanced_pointer = WorkspaceActivePointer {
            version: 2,
            pointer_version: 2,
            ..pointer.clone()
        };
        let advanced_assessment =
            assessment(&advanced_baseline, &next, MenuImpactLevel::Low, Vec::new());
        let mut stale_actor = request(&next, decision(&baseline, &next));
        stale_actor.expected_pointer_version = 2;
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &stale_actor,
                &Some(advanced_pointer.clone()),
                &Some(advanced_record.clone()),
                &next_record,
                &advanced_assessment,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut fresh_actor = request(&next, decision(&advanced_baseline, &next));
        fresh_actor.expected_pointer_version = 2;
        assert!(require_expected_revision(
            Direction::Publish,
            &fresh_actor,
            &Some(advanced_pointer.clone()),
            &Some(advanced_record.clone()),
            &next_record,
            &advanced_assessment,
        )
        .is_ok());
        fresh_actor.expected_pointer_version = 1;
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &fresh_actor,
                &Some(advanced_pointer),
                &Some(advanced_record),
                &next_record,
                &advanced_assessment,
            )
            .unwrap_err()),
            "WORKSPACE_REVISION_STALE_POINTER"
        );
    }

    #[test]
    fn rollback_rejects_stale_approval_after_permission_expansion() {
        let current = document(2);
        let target = document(1);
        let current_record = WorkspaceRevisionRecord {
            document: current.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        let target_record = WorkspaceRevisionRecord {
            document: target.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        let pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 2,
            pointer_version: 3,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        let mut expanded =
            assessment(&current, &target, MenuImpactLevel::Medium, Vec::new());
        expanded.requires_reapproval = true;
        expanded.menu_hash = "menu-hash-expanded".to_owned();
        let mut stale = request(&target, decision(&current, &target));
        stale.expected_pointer_version = 3;
        stale.decision.menu_hash = "menu-hash-before-expansion".to_owned();
        assert_eq!(
            code(&require_expected_revision(
                Direction::Rollback,
                &stale,
                &Some(pointer.clone()),
                &Some(current_record.clone()),
                &target_record,
                &expanded,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut unwidened = stale.clone();
        unwidened.decision.menu_hash = expanded.menu_hash.clone();
        assert_eq!(
            code(&require_expected_revision(
                Direction::Rollback,
                &unwidened,
                &Some(pointer.clone()),
                &Some(current_record.clone()),
                &target_record,
                &expanded,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let fresh_decision = expanded.decide(
            MenuHumanDecision::PublishApproved,
            Some("approver-1".to_owned()),
        );
        assert!(fresh_decision.widened_permissions);
        let mut fresh = request(&target, fresh_decision);
        fresh.expected_pointer_version = 3;
        assert!(require_expected_revision(
            Direction::Rollback,
            &fresh,
            &Some(pointer),
            &Some(current_record),
            &target_record,
            &expanded,
        )
        .is_ok());
    }

    #[test]
    fn concurrent_publish_rejects_approval_minted_before_menu_expansion() {
        let baseline = document(1);
        let candidate = document(2);
        let baseline_record = WorkspaceRevisionRecord {
            document: baseline.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        let candidate_record = WorkspaceRevisionRecord {
            document: candidate.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        let pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 1,
            pointer_version: 1,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        let reviewed = assessment(&baseline, &candidate, MenuImpactLevel::Low, Vec::new());
        let mut stale = request(&candidate, decision(&baseline, &candidate));
        stale.decision.menu_hash = reviewed.menu_hash.clone();
        let mut expanded = reviewed.clone();
        expanded.menu_hash = "menu-hash-expanded".to_owned();
        expanded.requires_reapproval = true;
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &stale,
                &Some(pointer.clone()),
                &Some(baseline_record.clone()),
                &candidate_record,
                &expanded,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut unwidened = stale.clone();
        unwidened.decision.menu_hash = expanded.menu_hash.clone();
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &unwidened,
                &Some(pointer.clone()),
                &Some(baseline_record.clone()),
                &candidate_record,
                &expanded,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let fresh_decision = expanded.decide(
            MenuHumanDecision::PublishApproved,
            Some("approver-1".to_owned()),
        );
        let fresh = request(&candidate, fresh_decision);
        assert!(require_expected_revision(
            Direction::Publish,
            &fresh,
            &Some(pointer),
            &Some(baseline_record),
            &candidate_record,
            &expanded,
        )
        .is_ok());
    }

    #[test]
    fn concurrent_rollback_rejects_superseded_baseline_and_forged_assessment() {
        let current = document(2);
        let target = document(1);
        let current_record = WorkspaceRevisionRecord {
            document: current.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        let target_record = WorkspaceRevisionRecord {
            document: target.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        let pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 2,
            pointer_version: 3,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        let assessed = assessment(&current, &target, MenuImpactLevel::Low, Vec::new());
        let mut req = request(&target, decision(&current, &target));
        req.expected_pointer_version = 3;
        assert!(require_expected_revision(
            Direction::Rollback,
            &req,
            &Some(pointer.clone()),
            &Some(current_record.clone()),
            &target_record,
            &assessed,
        )
        .is_ok());
        let advanced = document(3);
        let advanced_record = WorkspaceRevisionRecord {
            document: advanced.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_003,
        };
        let advanced_pointer = WorkspaceActivePointer {
            version: 3,
            pointer_version: 4,
            ..pointer.clone()
        };
        assert_eq!(
            code(&require_expected_revision(
                Direction::Rollback,
                &req,
                &Some(advanced_pointer.clone()),
                &Some(advanced_record.clone()),
                &target_record,
                &assessed,
            )
            .unwrap_err()),
            "WORKSPACE_REVISION_STALE_POINTER"
        );
        let mut refreshed = req.clone();
        refreshed.expected_pointer_version = 4;
        assert_eq!(
            code(&require_expected_revision(
                Direction::Rollback,
                &refreshed,
                &Some(advanced_pointer),
                &Some(advanced_record),
                &target_record,
                &assessed,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let forged = assessment(&advanced, &target, MenuImpactLevel::Low, Vec::new());
        assert_eq!(
            code(&require_expected_revision(
                Direction::Rollback,
                &req,
                &Some(pointer),
                &Some(current_record),
                &target_record,
                &forged,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    fn republish_fixture() -> (
        WorkspaceActivePointer,
        WorkspaceRevisionRecord,
        WorkspaceRevisionRecord,
        WorkspaceImpactAssessment,
        WorkspacePublishRequest,
    ) {
        let baseline = document(1);
        let candidate = document(2);
        let baseline_record = WorkspaceRevisionRecord {
            document: baseline.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        let candidate_record = WorkspaceRevisionRecord {
            document: candidate.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        let pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 1,
            pointer_version: 3,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        let assessed = assessment(&baseline, &candidate, MenuImpactLevel::Low, Vec::new());
        let mut req = request(&candidate, decision(&baseline, &candidate));
        req.expected_pointer_version = 3;
        (pointer, baseline_record, candidate_record, assessed, req)
    }

    #[test]
    fn fresh_same_actor_republish_after_rollback_is_accepted() {
        let (pointer, baseline_record, candidate_record, assessed, req) = republish_fixture();
        assert!(require_expected_revision(
            Direction::Publish,
            &req,
            &Some(pointer),
            &Some(baseline_record),
            &candidate_record,
            &assessed,
        )
        .is_ok());
    }

    #[test]
    fn consumed_grant_replay_after_rollback_is_rejected() {
        let (pointer, baseline_record, candidate_record, assessed, mut req) = republish_fixture();
        req.expected_pointer_version = 1;
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &req,
                &Some(pointer.clone()),
                &Some(baseline_record.clone()),
                &candidate_record,
                &assessed,
            )
            .unwrap_err()),
            "WORKSPACE_REVISION_STALE_POINTER"
        );
        let current = document(2);
        req.expected_pointer_version = 3;
        req.decision = decision(&current, &current);
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &req,
                &Some(pointer),
                &Some(baseline_record),
                &candidate_record,
                &assessed,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn final_guard_rejects_forged_assessment_diff_after_rollback() {
        let (pointer, baseline_record, candidate_record, assessed, req) = republish_fixture();
        assert!(require_expected_revision(
            Direction::Publish,
            &req,
            &Some(pointer.clone()),
            &Some(baseline_record.clone()),
            &candidate_record,
            &assessed,
        )
        .is_ok());
        let mut forged_diff = assessed.clone();
        forged_diff.diff.candidate_hash = "forged".to_owned();
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &req,
                &Some(pointer.clone()),
                &Some(baseline_record.clone()),
                &candidate_record,
                &forged_diff,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged_diff = assessed.clone();
        forged_diff.diff.baseline_version = 99;
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &req,
                &Some(pointer.clone()),
                &Some(baseline_record.clone()),
                &candidate_record,
                &forged_diff,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged_diff = assessed.clone();
        forged_diff.diff.company_id = "other-company".to_owned();
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &req,
                &Some(pointer.clone()),
                &Some(baseline_record.clone()),
                &candidate_record,
                &forged_diff,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged_identity = assessed.clone();
        forged_identity.workspace_id = "workspace-other".to_owned();
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &req,
                &Some(pointer),
                &Some(baseline_record),
                &candidate_record,
                &forged_identity,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn concurrent_rollback_then_publish_rejects_approval_after_field_revocation() {
        let baseline = document(1);
        let candidate = document(2);
        let baseline_record = WorkspaceRevisionRecord {
            document: baseline.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        let candidate_record = WorkspaceRevisionRecord {
            document: candidate.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        let pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 1,
            pointer_version: 4,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        let reviewed = assessment(&baseline, &candidate, MenuImpactLevel::Low, Vec::new());
        let mut stale_publish = request(&candidate, decision(&baseline, &candidate));
        stale_publish.expected_pointer_version = 4;
        assert!(require_expected_revision(
            Direction::Publish,
            &stale_publish,
            &Some(pointer.clone()),
            &Some(baseline_record.clone()),
            &candidate_record,
            &reviewed,
        )
        .is_ok());
        let mut revoked = reviewed.clone();
        revoked.menu_hash = "menu-hash-field-revoked".to_owned();
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &stale_publish,
                &Some(pointer.clone()),
                &Some(baseline_record.clone()),
                &candidate_record,
                &revoked,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let current_record = WorkspaceRevisionRecord {
            document: candidate.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        let target_record = WorkspaceRevisionRecord {
            document: baseline.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        let rollback_pointer = WorkspaceActivePointer {
            version: 2,
            pointer_version: 5,
            ..pointer
        };
        let rollback_reviewed =
            assessment(&candidate, &baseline, MenuImpactLevel::Low, Vec::new());
        let mut stale_rollback = request(&baseline, decision(&candidate, &baseline));
        stale_rollback.expected_pointer_version = 5;
        assert!(require_expected_revision(
            Direction::Rollback,
            &stale_rollback,
            &Some(rollback_pointer.clone()),
            &Some(current_record.clone()),
            &target_record,
            &rollback_reviewed,
        )
        .is_ok());
        let mut revoked_rollback = rollback_reviewed.clone();
        revoked_rollback.menu_hash = "menu-hash-field-revoked".to_owned();
        assert_eq!(
            code(&require_expected_revision(
                Direction::Rollback,
                &stale_rollback,
                &Some(rollback_pointer),
                &Some(current_record),
                &target_record,
                &revoked_rollback,
            )
            .unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn competing_publish_and_rollback_cycle_rejects_stale_swap_pointer() {
        let baseline = document(2);
        let candidate = document(3);
        let baseline_record = WorkspaceRevisionRecord {
            document: baseline.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        let candidate_record = WorkspaceRevisionRecord {
            document: candidate.clone(),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_003,
        };
        let assessed = assessment(&baseline, &candidate, MenuImpactLevel::Low, Vec::new());
        let mut stale = request(&candidate, decision(&baseline, &candidate));
        stale.expected_pointer_version = 2;
        let snapshot_pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 2,
            pointer_version: 2,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        assert!(require_expected_revision(
            Direction::Publish,
            &stale,
            &Some(snapshot_pointer.clone()),
            &Some(baseline_record.clone()),
            &candidate_record,
            &assessed,
        )
        .is_ok());
        let cycled_pointer = WorkspaceActivePointer {
            pointer_version: 4,
            updated_at: 1_700_000_400,
            ..snapshot_pointer
        };
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &stale,
                &Some(cycled_pointer.clone()),
                &Some(baseline_record.clone()),
                &candidate_record,
                &assessed,
            )
            .unwrap_err()),
            "WORKSPACE_REVISION_STALE_POINTER"
        );
        let mut fresh = stale.clone();
        fresh.expected_pointer_version = 4;
        assert!(require_expected_revision(
            Direction::Publish,
            &fresh,
            &Some(cycled_pointer),
            &Some(baseline_record),
            &candidate_record,
            &assessed,
        )
        .is_ok());
    }

    #[test]
    fn replay_accepts_identical_revision_with_regenerated_retry_timestamp() {
        let record = WorkspaceRevisionRecord {
            document: document(2),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_002,
        };
        let mut retry = record.clone();
        retry.created_at = 1_700_000_900;
        assert_eq!(
            replay_outcome(&record, &retry).unwrap(),
            WorkspaceRevisionInsert::Replayed
        );
        let mut forged = retry;
        forged.document.title = "Other title".to_owned();
        assert_eq!(
            code(&replay_outcome(&record, &forged).unwrap_err()),
            "WORKSPACE_REVISION_CONFLICT"
        );
    }

    #[test]
    fn expected_guard_rejects_foreign_workspace_candidate_and_baseline() {
        let (pointer, baseline_record, candidate_record, _assessed, req) = republish_fixture();
        let mut foreign_doc = candidate_record.document.clone();
        foreign_doc.id = "workspace-other".to_owned();
        let foreign_candidate = WorkspaceRevisionRecord {
            document: foreign_doc.clone(),
            created_by: candidate_record.created_by.clone(),
            created_at: candidate_record.created_at,
        };
        let foreign_assessed = assessment(
            &baseline_record.document,
            &foreign_doc,
            MenuImpactLevel::Low,
            Vec::new(),
        );
        let mut foreign_req = req.clone();
        foreign_req.decision = decision(&baseline_record.document, &foreign_doc);
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &foreign_req,
                &Some(pointer.clone()),
                &Some(baseline_record.clone()),
                &foreign_candidate,
                &foreign_assessed,
            )
            .unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut foreign_company_doc = candidate_record.document.clone();
        foreign_company_doc.company_id = "other-company".to_owned();
        let foreign_company_candidate = WorkspaceRevisionRecord {
            document: foreign_company_doc.clone(),
            created_by: candidate_record.created_by.clone(),
            created_at: candidate_record.created_at,
        };
        let foreign_company_assessed = assessment(
            &baseline_record.document,
            &foreign_company_doc,
            MenuImpactLevel::Low,
            Vec::new(),
        );
        let mut foreign_company_req = req.clone();
        foreign_company_req.decision =
            decision(&baseline_record.document, &foreign_company_doc);
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &foreign_company_req,
                &Some(pointer.clone()),
                &Some(baseline_record.clone()),
                &foreign_company_candidate,
                &foreign_company_assessed,
            )
            .unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut foreign_baseline_doc = baseline_record.document.clone();
        foreign_baseline_doc.id = "workspace-other".to_owned();
        let foreign_baseline = WorkspaceRevisionRecord {
            document: foreign_baseline_doc.clone(),
            created_by: baseline_record.created_by.clone(),
            created_at: baseline_record.created_at,
        };
        let foreign_pointer = WorkspaceActivePointer {
            workspace_id: "workspace-other".to_owned(),
            ..pointer
        };
        let foreign_baseline_assessed = assessment(
            &foreign_baseline_doc,
            &candidate_record.document,
            MenuImpactLevel::Low,
            Vec::new(),
        );
        let mut foreign_baseline_req = req;
        foreign_baseline_req.decision =
            decision(&foreign_baseline_doc, &candidate_record.document);
        assert_eq!(
            code(&require_expected_revision(
                Direction::Publish,
                &foreign_baseline_req,
                &Some(foreign_pointer),
                &Some(foreign_baseline),
                &candidate_record,
                &foreign_baseline_assessed,
            )
            .unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
    }

    fn draft_record(version: i64) -> WorkspaceRevisionRecord {
        let mut document = document(version);
        document.state = MenuDefinitionState::Draft;
        WorkspaceRevisionRecord {
            document,
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        }
    }

    fn promote_request(draft: &WorkspaceRevisionRecord) -> WorkspacePromoteRequest {
        let promoted = promoted_document(&draft.document, draft.document.version + 1);
        WorkspacePromoteRequest {
            company_id: draft.document.company_id.clone(),
            workspace_id: draft.document.id.clone(),
            draft_version: draft.document.version,
            expected_draft_hash: draft.document.content_hash(),
            expected_pointer_version: 0,
            decision: WorkspaceDecision {
                baseline_hash: promoted.content_hash(),
                candidate_hash: promoted.content_hash(),
                menu_hash: "menu-hash".to_owned(),
                baseline_version: promoted.version,
                candidate_version: promoted.version,
                widened_permissions: false,
                decision: MenuHumanDecision::PublishApproved,
                actor_id: Some("approver-1".to_owned()),
            },
            actor_id: "approver-1".to_owned(),
            now: 1_700_000_200,
            approved_fields: BTreeSet::new(),
        }
    }

    #[test]
    fn promoted_document_publishes_clone_at_new_version_only() {
        let draft = draft_record(2);
        let promoted = promoted_document(&draft.document, 3);
        assert_eq!(promoted.state, MenuDefinitionState::Published);
        assert_eq!(promoted.version, 3);
        assert_eq!(promoted.id, draft.document.id);
        assert_eq!(promoted.company_id, draft.document.company_id);
        assert_eq!(promoted.menu_id, draft.document.menu_id);
        assert_eq!(promoted.title, draft.document.title);
        assert_eq!(promoted.pages, draft.document.pages);
        assert_ne!(promoted.content_hash(), draft.document.content_hash());
        let text = serialized(&promoted).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["state"].as_str(), Some("published"));
        assert_eq!(value["version"].as_i64(), Some(3));
        assert_eq!(WorkspaceDocument::parse(&value).unwrap(), promoted);
    }

    #[test]
    fn promote_guard_accepts_draft_and_rejects_stale_foreign_or_settled() {
        let draft = draft_record(2);
        let req = promote_request(&draft);
        assert!(require_promotable(&req, &draft).is_ok());
        let mut published = draft.clone();
        published.document.state = MenuDefinitionState::Published;
        assert_eq!(
            code(&require_promotable(&req, &published).unwrap_err()),
            "WORKSPACE_REVISION_NOT_DRAFT"
        );
        let mut disabled = draft.clone();
        disabled.document.state = MenuDefinitionState::Disabled;
        assert_eq!(
            code(&require_promotable(&promote_request(&disabled), &disabled).unwrap_err()),
            "WORKSPACE_REVISION_NOT_DRAFT"
        );
        let mut stale = promote_request(&draft);
        stale.expected_draft_hash = "b".repeat(64);
        assert_eq!(
            code(&require_promotable(&stale, &draft).unwrap_err()),
            "WORKSPACE_REVISION_STALE_DRAFT"
        );
        let mut foreign_company = promote_request(&draft);
        foreign_company.company_id = "other-company".to_owned();
        assert_eq!(
            code(&require_promotable(&foreign_company, &draft).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        let mut foreign_workspace = promote_request(&draft);
        foreign_workspace.workspace_id = "workspace-other".to_owned();
        assert_eq!(
            code(&require_promotable(&foreign_workspace, &draft).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
    }

    #[test]
    fn promote_equivalence_replays_only_identical_published_clone() {
        let draft = draft_record(2);
        let mut published = draft.clone();
        published.document = promoted_document(&draft.document, 3);
        assert!(promote_equivalent(&draft, &published));
        let mut same_version = draft.clone();
        same_version.document = promoted_document(&draft.document, 2);
        assert!(promote_equivalent(&draft, &same_version));
        let mut forged = published.clone();
        forged.document.title = "Other title".to_owned();
        assert!(!promote_equivalent(&draft, &forged));
        let mut forged_pages = published.clone();
        forged_pages.document.pages[0].title = "Other page".to_owned();
        assert!(!promote_equivalent(&draft, &forged_pages));
        let mut other_author = published.clone();
        other_author.created_by = "editor-2".to_owned();
        assert!(!promote_equivalent(&draft, &other_author));
        assert!(!promote_equivalent(&draft, &draft));
    }

    #[test]
    fn promotion_version_superseded_and_direction_gates() {
        assert_eq!(next_promotion_version(0).unwrap(), 1);
        assert_eq!(next_promotion_version(2).unwrap(), 3);
        assert_eq!(next_promotion_version(MAX_SAFE - 1).unwrap(), MAX_SAFE);
        assert_eq!(
            code(&next_promotion_version(MAX_SAFE).unwrap_err()),
            "WORKSPACE_REVISION_VERSION_EXHAUSTED"
        );
        assert_eq!(
            code(&next_promotion_version(-1).unwrap_err()),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
        assert!(require_not_superseded(None, 2).is_ok());
        assert!(require_not_superseded(Some(2), 2).is_ok());
        assert!(require_not_superseded(Some(1), 2).is_ok());
        assert_eq!(
            code(&require_not_superseded(Some(3), 2).unwrap_err()),
            "WORKSPACE_REVISION_DRAFT_SUPERSEDED"
        );
        let promoted = next_promotion_version(2).unwrap();
        assert!(require_direction(Direction::Publish, promoted, Some(2)).is_ok());
        assert_eq!(
            code(&require_direction(Direction::Publish, promoted, Some(5)).unwrap_err()),
            "WORKSPACE_REVISION_VERSION_NOT_ADVANCING"
        );
        assert!(require_direction(Direction::Rollback, promoted, Some(5)).is_ok());
    }

    #[test]
    fn promote_actor_and_distinct_author_guards_reject_self_promotion() {
        let draft = draft_record(2);
        let req = promote_request(&draft);
        assert!(<PgWorkspaceRevision<'_>>::require_promotion_actor(&req, "approver-1").is_ok());
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_promotion_actor(&req, "editor-1")
                    .unwrap_err()
            ),
            "WORKSPACE_REVISION_NOT_AUTHORIZED"
        );
        assert!(
            <PgWorkspaceRevision<'_>>::require_distinct_author("approver-1", &draft.created_by)
                .is_ok()
        );
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_distinct_author(
                    &draft.created_by,
                    &draft.created_by,
                )
                .unwrap_err()
            ),
            "WORKSPACE_REVISION_NOT_AUTHORIZED"
        );
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_distinct_author(&req.actor_id, "approver-1")
                    .unwrap_err()
            ),
            "WORKSPACE_REVISION_NOT_AUTHORIZED"
        );
    }

    #[test]
    fn promote_pointer_cas_rejects_stale_expected_and_superseded_draft() {
        let baseline = WorkspaceRevisionRecord {
            document: document(1),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_001,
        };
        let pointer = WorkspaceActivePointer {
            company_id: "company".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            version: 1,
            pointer_version: 2,
            created_at: 1_700_000_100,
            updated_at: 1_700_000_100,
        };
        assert!(require_promotion_current(
            &Some(pointer.clone()),
            &Some(baseline.clone()),
            2,
            2,
            3,
        )
        .is_ok());
        assert_eq!(
            code(
                &require_promotion_current(
                    &Some(pointer.clone()),
                    &Some(baseline.clone()),
                    1,
                    2,
                    3,
                )
                .unwrap_err()
            ),
            "WORKSPACE_REVISION_STALE_POINTER"
        );
        assert_eq!(
            code(&require_promotion_current(&None, &None, 1, 2, 3).unwrap_err()),
            "WORKSPACE_REVISION_STALE_POINTER"
        );
        assert!(require_promotion_current(&None, &None, 0, 2, 3).is_ok());
        let draft = draft_record(2);
        let promoted_record = WorkspaceRevisionRecord {
            document: promoted_document(&draft.document, 3),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_200,
        };
        let replay_pointer = WorkspaceActivePointer {
            version: 3,
            pointer_version: 3,
            ..pointer.clone()
        };
        assert!(require_promotion_current(
            &Some(replay_pointer.clone()),
            &Some(promoted_record.clone()),
            3,
            2,
            3,
        )
        .is_ok());
        assert_eq!(
            code(
                &require_promotion_current(
                    &Some(replay_pointer),
                    &Some(promoted_record),
                    2,
                    2,
                    3,
                )
                .unwrap_err()
            ),
            "WORKSPACE_REVISION_STALE_POINTER"
        );
        let active_three = WorkspaceRevisionRecord {
            document: document(3),
            created_by: "editor-1".to_owned(),
            created_at: 1_700_000_003,
        };
        let pointer_three = WorkspaceActivePointer {
            version: 3,
            pointer_version: 4,
            ..pointer
        };
        assert_eq!(
            code(
                &require_promotion_current(
                    &Some(pointer_three),
                    &Some(active_three),
                    4,
                    2,
                    4,
                )
                .unwrap_err()
            ),
            "WORKSPACE_REVISION_DRAFT_SUPERSEDED"
        );
        let mut draft_baseline = baseline.clone();
        draft_baseline.document.state = MenuDefinitionState::Draft;
        let draft_pointer = WorkspaceActivePointer {
            version: 1,
            pointer_version: 5,
            ..WorkspaceActivePointer {
                company_id: "company".to_owned(),
                workspace_id: "workspace-shift".to_owned(),
                menu_id: "menu-shift-record".to_owned(),
                version: 1,
                pointer_version: 5,
                created_at: 1_700_000_100,
                updated_at: 1_700_000_100,
            }
        };
        assert_eq!(
            code(
                &require_promotion_current(
                    &Some(draft_pointer),
                    &Some(draft_baseline),
                    5,
                    2,
                    3,
                )
                .unwrap_err()
            ),
            "WORKSPACE_REVISION_STORED_INVALID"
        );
    }

    #[test]
    fn promote_decision_binding_rejects_stale_promoted_candidate() {
        let baseline = document(1);
        let draft = draft_record(2);
        let promoted = promoted_document(&draft.document, 3);
        let assessed = assessment(&baseline, &promoted, MenuImpactLevel::Low, Vec::new());
        let fresh = request(
            &promoted,
            assessed.decide(
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
            ),
        );
        assert!(require_identity(&fresh, &promoted, &baseline, &assessed).is_ok());
        let stale_candidate = request(&promoted, decision(&baseline, &promoted_document(&draft.document, 4)));
        assert_eq!(
            code(&require_identity(&stale_candidate, &promoted, &baseline, &assessed).unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged_hash = fresh.clone();
        forged_hash.decision.candidate_hash = "forged".to_owned();
        assert_eq!(
            code(&require_identity(&forged_hash, &promoted, &baseline, &assessed).unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged_menu = fresh.clone();
        forged_menu.decision.menu_hash = "menu-hash-after-edit".to_owned();
        assert_eq!(
            code(&require_identity(&forged_menu, &promoted, &baseline, &assessed).unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged_widened = fresh.clone();
        forged_widened.decision.widened_permissions = true;
        assert_eq!(
            code(&require_identity(&forged_widened, &promoted, &baseline, &assessed).unwrap_err()),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let replay_assessed =
            assessment(&promoted, &promoted, MenuImpactLevel::Low, Vec::new());
        let stale_replay = request(
            &promoted,
            assessed.decide(
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
            ),
        );
        assert_eq!(
            code(
                &require_identity(&stale_replay, &promoted, &promoted, &replay_assessed)
                    .unwrap_err()
            ),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn promote_decision_binding_accepts_first_promotion_self_baseline() {
        let draft = draft_record(2);
        let promoted = promoted_document(&draft.document, 3);
        let assessed = assessment(&promoted, &promoted, MenuImpactLevel::Low, Vec::new());
        let fresh = request(&promoted, promote_request(&draft).decision);
        assert!(require_identity(&fresh, &promoted, &promoted, &assessed).is_ok());
        let mut draft_baseline = fresh;
        draft_baseline.decision.baseline_hash = draft.document.content_hash();
        draft_baseline.decision.baseline_version = draft.document.version;
        assert_eq!(
            code(
                &require_identity(&draft_baseline, &promoted, &promoted, &assessed)
                    .unwrap_err()
            ),
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn promote_impact_guards_deny_high_impact_and_unapproved_routes() {
        let baseline = document(1);
        let draft = draft_record(2);
        let promoted = promoted_document(&draft.document, 3);
        let high = assessment(&baseline, &promoted, MenuImpactLevel::High, Vec::new());
        assert_eq!(
            code(
                &<PgWorkspaceRevision<'_>>::require_authorized(&high, true, &|_| true)
                    .unwrap_err()
            ),
            "WORKSPACE_REVISION_HIGH_IMPACT"
        );
        let organization = assessment(
            &baseline,
            &promoted,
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
            &promoted,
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

    const PG345_DDL: &str = r#"
CREATE TABLE public.workspace_document_revisions (
    company_id TEXT NOT NULL CHECK (char_length(company_id) BETWEEN 1 AND 180),
    workspace_id TEXT NOT NULL CHECK (char_length(workspace_id) BETWEEN 1 AND 180),
    menu_id TEXT NOT NULL CHECK (char_length(menu_id) BETWEEN 1 AND 180),
    version BIGINT NOT NULL CHECK (version > 0 AND version <= 9007199254740991),
    state TEXT NOT NULL CHECK (state IN ('draft', 'published', 'disabled')),
    content_hash TEXT NOT NULL CHECK (content_hash ~ '^[0-9a-f]{64}$'),
    document_json JSONB NOT NULL CHECK (COALESCE(
        jsonb_typeof(document_json) = 'object'
        AND document_json -> 'id' = to_jsonb(workspace_id)
        AND document_json -> 'companyId' = to_jsonb(company_id)
        AND document_json -> 'menuId' = to_jsonb(menu_id)
        AND document_json -> 'version' = to_jsonb(version)
        AND document_json -> 'state' = to_jsonb(state)
        AND jsonb_typeof(document_json -> 'title') = 'string'
        AND jsonb_typeof(document_json -> 'pages') = 'array'
        AND octet_length(document_json::text) <= 4194304,
        FALSE)),
    created_by TEXT NOT NULL CHECK (char_length(created_by) BETWEEN 1 AND 180),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    PRIMARY KEY (company_id, workspace_id, version)
);
CREATE INDEX workspace_document_revisions_menu
    ON public.workspace_document_revisions (company_id, menu_id, version);
CREATE INDEX workspace_document_revisions_company
    ON public.workspace_document_revisions (company_id, created_at);
CREATE TABLE public.workspace_document_active (
    company_id TEXT NOT NULL CHECK (char_length(company_id) BETWEEN 1 AND 180),
    workspace_id TEXT NOT NULL CHECK (char_length(workspace_id) BETWEEN 1 AND 180),
    menu_id TEXT NOT NULL CHECK (char_length(menu_id) BETWEEN 1 AND 180),
    version BIGINT NOT NULL CHECK (version > 0 AND version <= 9007199254740991),
    pointer_version BIGINT NOT NULL CHECK (pointer_version > 0 AND pointer_version <= 9007199254740991),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    updated_at BIGINT NOT NULL CHECK (updated_at > 0),
    PRIMARY KEY (company_id, workspace_id),
    FOREIGN KEY (company_id, workspace_id, version)
        REFERENCES public.workspace_document_revisions (company_id, workspace_id, version)
        ON DELETE RESTRICT ON UPDATE RESTRICT,
    CHECK (updated_at >= created_at)
);
CREATE TABLE public.workspace_document_activation_grants (
    grant_id TEXT NOT NULL CHECK (char_length(grant_id) BETWEEN 1 AND 180),
    company_id TEXT NOT NULL CHECK (char_length(company_id) BETWEEN 1 AND 180),
    workspace_id TEXT NOT NULL CHECK (char_length(workspace_id) BETWEEN 1 AND 180),
    menu_id TEXT NOT NULL CHECK (char_length(menu_id) BETWEEN 1 AND 180),
    candidate_version BIGINT NOT NULL CHECK (candidate_version > 0 AND candidate_version <= 9007199254740991),
    candidate_hash TEXT NOT NULL CHECK (candidate_hash ~ '^[0-9a-f]{64}$'),
    baseline_version BIGINT NOT NULL CHECK (baseline_version > 0 AND baseline_version <= 9007199254740991),
    baseline_hash TEXT NOT NULL CHECK (baseline_hash ~ '^[0-9a-f]{64}$'),
    menu_hash TEXT NOT NULL CHECK (menu_hash ~ '^[0-9a-f]{64}$'),
    actor_id TEXT NOT NULL CHECK (char_length(actor_id) BETWEEN 1 AND 180),
    expected_pointer_version BIGINT NOT NULL CHECK (expected_pointer_version >= 0 AND expected_pointer_version <= 9007199254740991),
    granted_at BIGINT NOT NULL CHECK (granted_at > 0),
    expires_at BIGINT NOT NULL CHECK (expires_at > granted_at),
    consumed_at BIGINT NULL,
    PRIMARY KEY (grant_id),
    CHECK (consumed_at IS NULL OR consumed_at >= granted_at)
);
CREATE INDEX workspace_document_activation_grants_scope
    ON public.workspace_document_activation_grants (company_id, workspace_id, candidate_version, expected_pointer_version)
    WHERE consumed_at IS NULL;
CREATE TABLE public.supplementary_menu_published(company_id text NOT NULL,menu_id text NOT NULL,version bigint NOT NULL,state text NOT NULL,definition_json jsonb NOT NULL,created_at bigint NOT NULL,updated_at bigint NOT NULL,PRIMARY KEY(company_id,menu_id));
CREATE TABLE public.supplementary_menu_pending_review(company_id text NOT NULL,menu_id text NOT NULL,draft_version bigint NOT NULL,definition_json jsonb NOT NULL,gate_json jsonb NOT NULL,actor_id text,decision text NOT NULL,created_at bigint NOT NULL,updated_at bigint NOT NULL,PRIMARY KEY(company_id,menu_id));
CREATE TABLE public.erpx_menu_form_submissions(id bigint GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,company_id text NOT NULL,menu_id text NOT NULL,menu_version bigint NOT NULL,idempotency_key text NOT NULL,actor_id text NOT NULL,branch_id text,department_id text,collection text NOT NULL,values_json jsonb NOT NULL,extension_values_json jsonb NOT NULL,preserved_json jsonb NOT NULL,created_at bigint NOT NULL,UNIQUE(company_id,menu_id,idempotency_key));
CREATE TABLE public.iam_members(company_id text NOT NULL,user_id text NOT NULL,status text NOT NULL,PRIMARY KEY(company_id,user_id));
CREATE TABLE public.assignments(id bigint PRIMARY KEY,company_id text NOT NULL,user_id text NOT NULL,role text NOT NULL,scope_kind text NOT NULL,scope_node_id text NOT NULL);
CREATE TABLE public.organization_nodes(id text NOT NULL,company_id text NOT NULL,kind text NOT NULL,status text NOT NULL,branch_id text);
CREATE FUNCTION public.iam_assignment_active(bigint,bigint) RETURNS boolean LANGUAGE sql IMMUTABLE AS $$ SELECT true $$;
CREATE FUNCTION public.iam_principal_active(text,text,bigint) RETURNS boolean LANGUAGE sql IMMUTABLE AS $$ SELECT true $$;
CREATE TABLE public.iam_permissions(id text PRIMARY KEY,definition jsonb NOT NULL);
CREATE TABLE public.iam_roles(company_id text NOT NULL,id text NOT NULL,name text NOT NULL,built_in boolean NOT NULL DEFAULT false,published_revision integer NOT NULL DEFAULT 0,status text NOT NULL DEFAULT 'active' CHECK(status IN ('active','archived')),PRIMARY KEY(company_id,id));
CREATE TABLE public.iam_role_revisions(company_id text NOT NULL,role_id text NOT NULL,revision integer NOT NULL CHECK(revision>0),permissions_json jsonb NOT NULL,grantable_json jsonb NOT NULL DEFAULT '[]',scopes_json jsonb NOT NULL,created_by text NOT NULL,created_at bigint NOT NULL,PRIMARY KEY(company_id,role_id,revision),FOREIGN KEY(company_id,role_id) REFERENCES public.iam_roles(company_id,id));
INSERT INTO public.iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','staff','staff',false,1,'active');
INSERT INTO public.iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','staff',1,'[]','[]','["holding"]','system',0);
INSERT INTO public.iam_permissions(id,definition) VALUES('organization.manage','{"id":"organization.manage","availability":"live"}');
INSERT INTO public.iam_permissions(id,definition) VALUES('managers','{"id":"managers","availability":"live"}');
INSERT INTO public.iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','organization.manage','organization.manage',false,1,'active');
INSERT INTO public.iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','organization.manage',1,'["organization.manage"]','[]','["holding"]','system',0);
INSERT INTO public.iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','managers','managers',false,1,'active');
INSERT INTO public.iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','managers',1,'["managers"]','[]','["holding"]','system',0);
CREATE FUNCTION public.iam_role_allows(role_key text,company_key text,permission_key text) RETURNS boolean LANGUAGE sql STABLE AS $$ SELECT EXISTS(SELECT 1 FROM public.iam_roles r JOIN public.iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision JOIN public.iam_permissions p ON p.id=permission_key AND p.definition->>'availability'='live' WHERE r.id=role_key AND r.company_id IN ('*',company_key) AND r.status='active' AND v.permissions_json @> jsonb_build_array(permission_key)) $$;
CREATE FUNCTION workspace_document_revision_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'WORKSPACE_DOCUMENT_REVISION_IMMUTABLE' USING ERRCODE = '23514';
END $$;
CREATE TRIGGER workspace_document_revision_immutable BEFORE UPDATE OR DELETE ON workspace_document_revisions
    FOR EACH ROW EXECUTE FUNCTION workspace_document_revision_immutable();
CREATE FUNCTION public.workspace_document_strip_presentation(p_value JSONB, p_in_props BOOLEAN) RETURNS JSONB LANGUAGE plpgsql IMMUTABLE SET search_path = pg_catalog, pg_temp AS $$
DECLARE
    prop_key TEXT;
    prop_value JSONB;
    item JSONB;
    result JSONB;
    parts JSONB;
BEGIN
    IF p_value IS NULL THEN
        RETURN NULL;
    END IF;
    IF jsonb_typeof(p_value) = 'object' THEN
        result := '{}'::JSONB;
        FOR prop_key, prop_value IN SELECT * FROM jsonb_each(p_value) LOOP
            IF p_in_props THEN
                IF prop_key <> 'label' THEN
                    result := result || jsonb_build_object(prop_key, public.workspace_document_strip_presentation(prop_value, TRUE));
                END IF;
            ELSIF prop_key IN ('title', 'label', 'text') THEN
                NULL;
            ELSIF prop_key = 'props' THEN
                result := result || jsonb_build_object(prop_key, public.workspace_document_strip_presentation(prop_value, TRUE));
            ELSE
                result := result || jsonb_build_object(prop_key, public.workspace_document_strip_presentation(prop_value, FALSE));
            END IF;
        END LOOP;
        RETURN result;
    ELSIF jsonb_typeof(p_value) = 'array' THEN
        parts := '[]'::JSONB;
        FOR item IN SELECT * FROM jsonb_array_elements(p_value) LOOP
            parts := parts || jsonb_build_array(public.workspace_document_strip_presentation(item, p_in_props));
        END LOOP;
        RETURN parts;
    ELSE
        RETURN p_value;
    END IF;
END $$;
CREATE FUNCTION workspace_document_grant_guard() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
    revision_hash TEXT;
    revision_creator TEXT;
    revision_state TEXT;
    baseline_hash_db TEXT;
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_DELETE_FORBIDDEN' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'INSERT' THEN
        SELECT content_hash, created_by, state INTO revision_hash, revision_creator, revision_state
            FROM public.workspace_document_revisions
            WHERE company_id = NEW.company_id AND workspace_id = NEW.workspace_id
              AND version = NEW.candidate_version AND menu_id = NEW.menu_id;
        IF revision_hash IS NULL OR revision_hash IS DISTINCT FROM NEW.candidate_hash THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH' USING ERRCODE = '23514';
        END IF;
        IF revision_state IS DISTINCT FROM 'published' THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_NOT_PUBLISHED' USING ERRCODE = '23514';
        END IF;
        SELECT content_hash INTO baseline_hash_db
            FROM public.workspace_document_revisions
            WHERE company_id = NEW.company_id AND workspace_id = NEW.workspace_id
              AND version = NEW.baseline_version;
        IF baseline_hash_db IS NULL OR baseline_hash_db IS DISTINCT FROM NEW.baseline_hash THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH' USING ERRCODE = '23514';
        END IF;
        IF revision_creator = NEW.actor_id THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_SAME_ACTOR' USING ERRCODE = '23514';
        END IF;
        IF NOT EXISTS (
            SELECT 1 FROM public.iam_members m
            WHERE m.company_id = NEW.company_id AND m.user_id = NEW.actor_id AND m.status = 'active'
        ) OR NOT EXISTS (
            SELECT 1 FROM public.assignments a
            WHERE a.company_id = NEW.company_id AND a.user_id = NEW.actor_id
              AND public.iam_assignment_active(a.id, NEW.granted_at)
              AND public.iam_principal_active(NEW.actor_id, NEW.company_id, NEW.granted_at)
        ) THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_PRINCIPAL_INACTIVE' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF OLD.consumed_at IS NOT NULL
        OR NEW.consumed_at IS NULL
        OR NEW.grant_id IS DISTINCT FROM OLD.grant_id
        OR NEW.company_id IS DISTINCT FROM OLD.company_id
        OR NEW.workspace_id IS DISTINCT FROM OLD.workspace_id
        OR NEW.menu_id IS DISTINCT FROM OLD.menu_id
        OR NEW.candidate_version IS DISTINCT FROM OLD.candidate_version
        OR NEW.candidate_hash IS DISTINCT FROM OLD.candidate_hash
        OR NEW.baseline_version IS DISTINCT FROM OLD.baseline_version
        OR NEW.baseline_hash IS DISTINCT FROM OLD.baseline_hash
        OR NEW.menu_hash IS DISTINCT FROM OLD.menu_hash
        OR NEW.actor_id IS DISTINCT FROM OLD.actor_id
        OR NEW.expected_pointer_version IS DISTINCT FROM OLD.expected_pointer_version
        OR NEW.granted_at IS DISTINCT FROM OLD.granted_at
        OR NEW.expires_at IS DISTINCT FROM OLD.expires_at THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_UPDATE_INVALID' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workspace_document_grant_guard BEFORE INSERT OR UPDATE OR DELETE ON workspace_document_activation_grants
    FOR EACH ROW EXECUTE FUNCTION workspace_document_grant_guard();
CREATE FUNCTION workspace_document_active_guard() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
    revision_menu TEXT;
    revision_state TEXT;
    revision_hash TEXT;
    expected_pointer BIGINT;
    grant_key TEXT;
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_DELETE_FORBIDDEN' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'INSERT' THEN
        IF NEW.pointer_version <> 1 THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_CAS_INVALID' USING ERRCODE = '23514';
        END IF;
        expected_pointer := 0;
    ELSE
        IF NEW.company_id IS DISTINCT FROM OLD.company_id
            OR NEW.workspace_id IS DISTINCT FROM OLD.workspace_id
            OR NEW.created_at IS DISTINCT FROM OLD.created_at
            OR NEW.pointer_version <> OLD.pointer_version + 1
            OR NEW.updated_at < OLD.updated_at THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_CAS_INVALID' USING ERRCODE = '23514';
        END IF;
        expected_pointer := OLD.pointer_version;
    END IF;
    SELECT menu_id, state, content_hash INTO revision_menu, revision_state, revision_hash
        FROM public.workspace_document_revisions
        WHERE company_id = NEW.company_id AND workspace_id = NEW.workspace_id AND version = NEW.version;
    IF revision_menu IS NULL OR revision_menu IS DISTINCT FROM NEW.menu_id THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_MENU_MISMATCH' USING ERRCODE = '23514';
    END IF;
    IF revision_state IS DISTINCT FROM 'published' THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_NOT_PUBLISHED' USING ERRCODE = '23514';
    END IF;
    SELECT grant_id INTO grant_key FROM public.workspace_document_activation_grants
        WHERE company_id = NEW.company_id AND workspace_id = NEW.workspace_id
          AND menu_id = NEW.menu_id AND candidate_version = NEW.version
          AND candidate_hash = revision_hash
          AND expected_pointer_version = expected_pointer
          AND consumed_at IS NULL
          AND granted_at <= NEW.updated_at AND NEW.updated_at <= expires_at
        ORDER BY granted_at, grant_id
        LIMIT 1
        FOR UPDATE;
    IF grant_key IS NULL THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_GRANT_REQUIRED' USING ERRCODE = '23514';
    END IF;
    UPDATE public.workspace_document_activation_grants SET consumed_at = NEW.updated_at WHERE grant_id = grant_key;
    RETURN NEW;
END $$;
CREATE TRIGGER workspace_document_active_guard BEFORE INSERT OR UPDATE OR DELETE ON workspace_document_active
    FOR EACH ROW EXECUTE FUNCTION workspace_document_active_guard();
CREATE FUNCTION public.workspace_document_create_activation_grant(
    p_grant_id TEXT,
    p_company_id TEXT,
    p_workspace_id TEXT,
    p_menu_id TEXT,
    p_candidate_version BIGINT,
    p_candidate_hash TEXT,
    p_baseline_version BIGINT,
    p_baseline_hash TEXT,
    p_menu_hash TEXT,
    p_actor_id TEXT,
    p_expected_pointer_version BIGINT,
    p_granted_at BIGINT,
    p_expires_at BIGINT,
    p_requires_organization BOOLEAN,
    p_required_roles TEXT[]
) RETURNS TEXT LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
    candidate_menu TEXT;
    candidate_state TEXT;
    candidate_hash_db TEXT;
    candidate_creator TEXT;
    candidate_doc JSONB;
    baseline_menu TEXT;
    baseline_hash_db TEXT;
    baseline_doc JSONB;
    active_version BIGINT;
    derived_organization BOOLEAN := FALSE;
    published_doc JSONB;
    draft_doc JSONB;
    field_name TEXT;
    pub_field JSONB;
    draft_field JSONB;
    pub_write TEXT[];
    pub_read TEXT[];
    pub_export TEXT[];
    draft_write TEXT[];
    draft_read TEXT[];
    draft_export TEXT[];
    derived_tags TEXT[] := '{}'::TEXT[];
    tmp_tags TEXT[];
    menu_tag TEXT;
    required_role TEXT;
BEGIN
    SELECT menu_id, state, content_hash, created_by, document_json
        INTO candidate_menu, candidate_state, candidate_hash_db, candidate_creator, candidate_doc
        FROM public.workspace_document_revisions
        WHERE company_id = p_company_id AND workspace_id = p_workspace_id AND version = p_candidate_version;
    IF NOT FOUND OR candidate_menu IS DISTINCT FROM p_menu_id
        OR candidate_hash_db IS DISTINCT FROM p_candidate_hash
        OR candidate_state IS DISTINCT FROM 'published' THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH' USING ERRCODE = '23514';
    END IF;
    SELECT menu_id, content_hash, document_json
        INTO baseline_menu, baseline_hash_db, baseline_doc
        FROM public.workspace_document_revisions
        WHERE company_id = p_company_id AND workspace_id = p_workspace_id AND version = p_baseline_version;
    IF NOT FOUND OR baseline_hash_db IS DISTINCT FROM p_baseline_hash THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH' USING ERRCODE = '23514';
    END IF;
    SELECT version INTO active_version
        FROM public.workspace_document_active
        WHERE company_id = p_company_id AND workspace_id = p_workspace_id;
    IF FOUND THEN
        IF active_version <> p_baseline_version THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_BASELINE_MISMATCH' USING ERRCODE = '23514';
        END IF;
    ELSIF p_baseline_version <> p_candidate_version OR p_baseline_hash IS DISTINCT FROM p_candidate_hash THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_BASELINE_MISMATCH' USING ERRCODE = '23514';
    END IF;
    IF p_actor_id = candidate_creator THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_SAME_ACTOR' USING ERRCODE = '23514';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM public.iam_members m
        WHERE m.company_id = p_company_id AND m.user_id = p_actor_id AND m.status = 'active'
    ) OR NOT EXISTS (
        SELECT 1 FROM public.assignments a
        WHERE a.company_id = p_company_id AND a.user_id = p_actor_id
          AND public.iam_assignment_active(a.id, p_granted_at)
          AND public.iam_principal_active(p_actor_id, p_company_id, p_granted_at)
    ) THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_PRINCIPAL_INACTIVE' USING ERRCODE = '23514';
    END IF;
    IF baseline_menu IS DISTINCT FROM candidate_menu THEN
        derived_organization := TRUE;
    END IF;
    IF public.workspace_document_strip_presentation(candidate_doc - 'version', FALSE)
        IS DISTINCT FROM public.workspace_document_strip_presentation(baseline_doc - 'version', FALSE) THEN
        derived_organization := TRUE;
    END IF;
    IF p_candidate_version <= p_baseline_version
        AND (candidate_doc - 'version') IS DISTINCT FROM (baseline_doc - 'version') THEN
        derived_organization := TRUE;
    END IF;
    IF baseline_menu = candidate_menu THEN
        SELECT definition_json INTO published_doc
            FROM public.supplementary_menu_published
            WHERE company_id = p_company_id AND menu_id = p_menu_id;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_MENU_NOT_FOUND' USING ERRCODE = '23514';
        END IF;
        SELECT definition_json INTO draft_doc
            FROM public.supplementary_menu_pending_review
            WHERE company_id = p_company_id AND menu_id = p_menu_id;
        IF NOT FOUND THEN
            draft_doc := published_doc;
        END IF;
        FOR field_name IN
            SELECT DISTINCT name FROM (
                SELECT f->>'name' AS name FROM jsonb_array_elements(COALESCE(published_doc->'fields', '[]'::JSONB)) f
                UNION ALL
                SELECT f->>'name' AS name FROM jsonb_array_elements(COALESCE(draft_doc->'fields', '[]'::JSONB)) f
            ) all_names
        LOOP
            pub_field := NULL;
            SELECT f INTO pub_field FROM jsonb_array_elements(COALESCE(published_doc->'fields', '[]'::JSONB)) f
                WHERE f->>'name' = field_name LIMIT 1;
            draft_field := NULL;
            SELECT f INTO draft_field FROM jsonb_array_elements(COALESCE(draft_doc->'fields', '[]'::JSONB)) f
                WHERE f->>'name' = field_name LIMIT 1;
            pub_write := CASE WHEN pub_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(pub_field->'audience'), 0) = 0 THEN ARRAY['*']::TEXT[]
                ELSE ARRAY(SELECT jsonb_array_elements_text(pub_field->'audience')) END;
            pub_read := CASE WHEN pub_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(pub_field->'readAudience'), 0) = 0 THEN pub_write
                ELSE ARRAY(SELECT jsonb_array_elements_text(pub_field->'readAudience')) END;
            pub_export := CASE WHEN pub_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(pub_field->'exportAudience'), 0) = 0 THEN pub_read
                ELSE ARRAY(SELECT jsonb_array_elements_text(pub_field->'exportAudience')) END;
            draft_write := CASE WHEN draft_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(draft_field->'audience'), 0) = 0 THEN ARRAY['*']::TEXT[]
                ELSE ARRAY(SELECT jsonb_array_elements_text(draft_field->'audience')) END;
            draft_read := CASE WHEN draft_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(draft_field->'readAudience'), 0) = 0 THEN draft_write
                ELSE ARRAY(SELECT jsonb_array_elements_text(draft_field->'readAudience')) END;
            draft_export := CASE WHEN draft_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(draft_field->'exportAudience'), 0) = 0 THEN draft_read
                ELSE ARRAY(SELECT jsonb_array_elements_text(draft_field->'exportAudience')) END;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(draft_write) AS tag EXCEPT SELECT unnest(pub_write)) gained;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(pub_write) AS tag EXCEPT SELECT unnest(draft_write)) lost;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(draft_read) AS tag EXCEPT SELECT unnest(pub_read)) gained;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(pub_read) AS tag EXCEPT SELECT unnest(draft_read)) lost;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(draft_export) AS tag EXCEPT SELECT unnest(pub_export)) gained;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(pub_export) AS tag EXCEPT SELECT unnest(draft_export)) lost;
            derived_tags := derived_tags || tmp_tags;
        END LOOP;
        IF cardinality(derived_tags) > 0 THEN
        FOREACH menu_tag IN ARRAY derived_tags LOOP
            IF menu_tag = '*' THEN
                derived_organization := TRUE;
            ELSIF NOT EXISTS (
                SELECT 1 FROM public.assignments a
                WHERE a.company_id = p_company_id AND a.user_id = p_actor_id
                  AND public.iam_assignment_active(a.id, p_granted_at)
                  AND public.iam_principal_active(p_actor_id, p_company_id, p_granted_at)
                  AND public.iam_role_allows(a.role, p_company_id, menu_tag)
            ) THEN
                RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_ROLE_REQUIRED' USING ERRCODE = '23514';
            END IF;
        END LOOP;
        END IF;
    END IF;
    IF (COALESCE(p_requires_organization, FALSE) OR derived_organization) AND NOT EXISTS (
        SELECT 1 FROM public.assignments a
        WHERE a.company_id = p_company_id AND a.user_id = p_actor_id
          AND public.iam_assignment_active(a.id, p_granted_at)
          AND public.iam_principal_active(p_actor_id, p_company_id, p_granted_at)
          AND public.iam_role_allows(a.role, p_company_id, 'organization.manage')
    ) THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_ORGANIZATION_REQUIRED' USING ERRCODE = '23514';
    END IF;
    IF p_required_roles IS NOT NULL AND cardinality(p_required_roles) > 0 THEN
        FOREACH required_role IN ARRAY p_required_roles LOOP
            IF NOT EXISTS (
                SELECT 1 FROM public.assignments a
                WHERE a.company_id = p_company_id AND a.user_id = p_actor_id
                  AND public.iam_assignment_active(a.id, p_granted_at)
                  AND public.iam_principal_active(p_actor_id, p_company_id, p_granted_at)
                  AND public.iam_role_allows(a.role, p_company_id, required_role)
            ) THEN
                RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_ROLE_REQUIRED' USING ERRCODE = '23514';
            END IF;
        END LOOP;
    END IF;
    INSERT INTO public.workspace_document_activation_grants(
        grant_id, company_id, workspace_id, menu_id, candidate_version, candidate_hash,
        baseline_version, baseline_hash, menu_hash, actor_id, expected_pointer_version,
        granted_at, expires_at)
    VALUES (
        p_grant_id, p_company_id, p_workspace_id, p_menu_id, p_candidate_version, p_candidate_hash,
        p_baseline_version, p_baseline_hash, p_menu_hash, p_actor_id, p_expected_pointer_version,
        p_granted_at, p_expires_at);
    RETURN p_grant_id;
END $$;
REVOKE ALL ON FUNCTION public.workspace_document_create_activation_grant(TEXT, TEXT, TEXT, TEXT, BIGINT, TEXT, BIGINT, TEXT, TEXT, TEXT, BIGINT, BIGINT, BIGINT, BOOLEAN, TEXT[]) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.workspace_document_strip_presentation(JSONB, BOOLEAN) FROM PUBLIC;
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); BEGIN
    IF right(current_user, 10) = '_migration' AND EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = app_role) THEN
        EXECUTE format('GRANT SELECT, INSERT ON public.workspace_document_revisions TO %I', app_role);
        EXECUTE format('GRANT SELECT, INSERT, UPDATE ON public.workspace_document_active TO %I', app_role);
        EXECUTE format('GRANT SELECT ON public.workspace_document_activation_grants TO %I', app_role);
        EXECUTE format('GRANT EXECUTE ON FUNCTION public.workspace_document_create_activation_grant(TEXT, TEXT, TEXT, TEXT, BIGINT, TEXT, BIGINT, TEXT, TEXT, TEXT, BIGINT, BIGINT, BIGINT, BOOLEAN, TEXT[]) TO %I', app_role);
    END IF;
END; $$;
"#;

    fn pg345_admin_options() -> sqlx::postgres::PgConnectOptions {
        use std::str::FromStr as _;
        let url = std::env::var("ERPX_TEST_ADMIN_URL").expect("ERPX_TEST_ADMIN_URL required");
        let options =
            sqlx::postgres::PgConnectOptions::from_str(&url).expect("invalid ERPX_TEST_ADMIN_URL");
        assert!(
            matches!(options.get_host(), "127.0.0.1" | "localhost" | "::1"),
            "ERPX_TEST_ADMIN_URL host must be loopback"
        );
        options
    }

    async fn pg345_database(
        options: &sqlx::postgres::PgConnectOptions,
    ) -> (String, PgConnection) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        );
        let name = format!("erpx_dev_rust_pg345_{token}");
        let mut admin = PgConnection::connect_with(options)
            .await
            .expect("test administrator unavailable");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let mut conn = PgConnection::connect_with(&options.clone().database(&name))
            .await
            .unwrap();
        sqlx::raw_sql(PG345_DDL).execute(&mut conn).await.unwrap();
        (name, conn)
    }

    async fn pg345_drop(options: &sqlx::postgres::PgConnectOptions, name: &str) {
        let mut admin = PgConnection::connect_with(options)
            .await
            .expect("test administrator unavailable");
        for attempt in 0..30 {
            match sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut admin)
                .await
            {
                Ok(_) => return,
                Err(error) => {
                    if attempt == 29 {
                        panic!("drop pg345 database failed: {error}");
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
            }
        }
    }

    fn pg345_menu() -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![MenuField {
                name: "shift_note".to_owned(),
                label: "shift.note".to_owned(),
                kind: MenuFieldKind::Text,
                required: false,
                validation: None,
                default: None,
                audience: Vec::new(),
                read_audience: Vec::new(),
                export_audience: Vec::new(),
                extension_field: "shift.note".to_owned(),
            }],
        }
    }

    fn pg345_decision(
        baseline: &WorkspaceDocument,
        candidate: &WorkspaceDocument,
        menu: &MenuDefinition,
    ) -> WorkspaceDecision {
        let assessment = assess_workspace_revision(baseline, candidate, menu, menu).unwrap();
        WorkspaceDecision {
            baseline_hash: baseline.content_hash(),
            candidate_hash: candidate.content_hash(),
            menu_hash: assessment.menu_hash,
            baseline_version: baseline.version,
            candidate_version: candidate.version,
            widened_permissions: assessment.requires_reapproval,
            decision: MenuHumanDecision::PublishApproved,
            actor_id: Some("approver-1".to_owned()),
        }
    }

    fn pg345_request(
        candidate: &WorkspaceDocument,
        decision: WorkspaceDecision,
        expected_pointer_version: i64,
        now: i64,
    ) -> WorkspacePublishRequest {
        WorkspacePublishRequest {
            company_id: candidate.company_id.clone(),
            workspace_id: candidate.id.clone(),
            candidate_version: candidate.version,
            expected_pointer_version,
            decision,
            approved_fields: BTreeSet::from(["shift.note".to_owned()]),
            actor_id: "approver-1".to_owned(),
            now,
        }
    }

    fn pg345_gained_document(version: i64) -> WorkspaceDocument {
        let mut document = document(version);
        document.id = "workspace-gained".to_owned();
        document.menu_id = "menu-gained".to_owned();
        document
    }

    fn pg345_gained_menu(version: i64, audience: Vec<String>) -> MenuDefinition {
        let mut menu = pg345_menu();
        menu.id = "menu-gained".to_owned();
        menu.version = version;
        menu.fields[0].audience = audience;
        menu
    }

    fn pg345_gained_decision(
        baseline: &WorkspaceDocument,
        candidate: &WorkspaceDocument,
        published: &MenuDefinition,
        draft: &MenuDefinition,
        actor: &str,
    ) -> WorkspaceDecision {
        let assessment = assess_workspace_revision(baseline, candidate, published, draft).unwrap();
        WorkspaceDecision {
            baseline_hash: baseline.content_hash(),
            candidate_hash: candidate.content_hash(),
            menu_hash: assessment.menu_hash,
            baseline_version: baseline.version,
            candidate_version: candidate.version,
            widened_permissions: assessment.requires_reapproval,
            decision: MenuHumanDecision::PublishApproved,
            actor_id: Some(actor.to_owned()),
        }
    }

    #[tokio::test]
    #[ignore = "requires ERPX_TEST_ADMIN_URL loopback disposable database"]
    async fn pg345_revision_insert_read_publish_rollback() {
        let options = pg345_admin_options();
        let (name, conn) = pg345_database(&options).await;
        let run = tokio::spawn(async move {
            let mut conn = conn;
            let menu = pg345_menu();
            let definition = serde_json::to_value(&menu).unwrap();
            sqlx::query("INSERT INTO public.supplementary_menu_published(company_id,menu_id,version,state,definition_json,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$6)")
                .bind("company")
                .bind("menu-shift-record")
                .bind(1_i64)
                .bind("published")
                .bind(&definition)
                .bind(1_700_000_000_000_i64)
                .execute(&mut conn)
                .await
                .unwrap();
            for (id, user) in [(1_i64, "editor-1"), (2_i64, "approver-1")] {
                sqlx::query("INSERT INTO public.iam_members(company_id,user_id,status) VALUES('company',$1,'active')")
                    .bind(user)
                    .execute(&mut conn)
                    .await
                    .unwrap();
                sqlx::query("INSERT INTO public.assignments(id,company_id,user_id,role,scope_kind,scope_node_id) VALUES($1,'company',$2,'staff','holding','holding-1')")
                    .bind(id)
                    .bind(user)
                    .execute(&mut conn)
                    .await
                    .unwrap();
            }
            let approved: BTreeSet<String> = BTreeSet::from(["shift.note".to_owned()]);
            let doc1 = document(1);
            let doc2 = document(2);
            let record1 = WorkspaceRevisionRecord {
                document: doc1.clone(),
                created_by: "editor-1".to_owned(),
                created_at: 1_700_000_000_000,
            };
            let record2 = WorkspaceRevisionRecord {
                document: doc2.clone(),
                created_by: "editor-1".to_owned(),
                created_at: 1_700_000_000_000,
            };
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let inserted = {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                adapter
                    .insert_revision(&record1, &approved)
                    .await
                    .unwrap()
            };
            assert_eq!(inserted, WorkspaceRevisionInsert::Inserted);
            tx.commit().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let (read, replayed) = {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                let read = adapter
                    .revision("company", "workspace-shift", 1)
                    .await
                    .unwrap();
                let replayed = adapter
                    .insert_revision(&record1, &approved)
                    .await
                    .unwrap();
                (read, replayed)
            };
            assert_eq!(read, Some(record1.clone()));
            assert_eq!(replayed, WorkspaceRevisionInsert::Replayed);
            tx.commit().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                assert_eq!(
                    adapter
                        .insert_revision(&record2, &approved)
                        .await
                        .unwrap(),
                    WorkspaceRevisionInsert::Inserted
                );
            }
            tx.rollback().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let after_rollback = {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                adapter
                    .revision("company", "workspace-shift", 2)
                    .await
                    .unwrap()
            };
            assert_eq!(after_rollback, None);
            assert_eq!(
                {
                    let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                    adapter
                        .insert_revision(&record2, &approved)
                        .await
                        .unwrap()
                },
                WorkspaceRevisionInsert::Inserted
            );
            tx.commit().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                adapter
                    .publish(&pg345_request(
                        &doc1,
                        pg345_decision(&doc1, &doc1, &menu),
                        0,
                        1_700_000_100_000,
                    ))
                    .await
                    .unwrap();
            }
            tx.commit().await.unwrap();
            let mut stale = pg345_request(
                &doc2,
                pg345_decision(&doc1, &doc2, &menu),
                1,
                1_700_000_100_500,
            );
            stale.decision.candidate_hash = "forged".to_owned();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                let err = adapter.publish(&stale).await.unwrap_err();
                assert_eq!(code(&err), "WORKSPACE_IMPACT_STALE_DECISION");
            }
            tx.rollback().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                adapter
                    .publish(&pg345_request(
                        &doc2,
                        pg345_decision(&doc1, &doc2, &menu),
                        1,
                        1_700_000_101_000,
                    ))
                    .await
                    .unwrap();
            }
            tx.commit().await.unwrap();
            let mut unwidened = pg345_request(
                &doc2,
                pg345_decision(&doc1, &doc2, &menu),
                2,
                1_700_000_100_750,
            );
            unwidened.decision.widened_permissions = true;
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                let err = adapter.publish(&unwidened).await.unwrap_err();
                assert_eq!(code(&err), "WORKSPACE_IMPACT_STALE_DECISION");
            }
            tx.rollback().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                adapter
                    .rollback(&pg345_request(
                        &doc1,
                        pg345_decision(&doc2, &doc1, &menu),
                        2,
                        1_700_000_102_000,
                    ))
                    .await
                    .unwrap();
                let active = adapter
                    .active_revision("company", "workspace-shift")
                    .await
                    .unwrap();
                assert_eq!(active, Some(record1));
                let pointer = adapter.active("company", "workspace-shift").await.unwrap();
                let pointer = pointer.unwrap();
                assert_eq!(pointer.version, 1);
                assert_eq!(pointer.pointer_version, 3);
            }
            tx.commit().await.unwrap();
            let gained_published = pg345_gained_menu(1, vec!["managers".to_owned()]);
            let gained_widened = pg345_gained_menu(2, Vec::new());
            sqlx::query("INSERT INTO public.supplementary_menu_published(company_id,menu_id,version,state,definition_json,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$6)")
                .bind("company")
                .bind("menu-gained")
                .bind(1_i64)
                .bind("published")
                .bind(serde_json::to_value(&gained_published).unwrap())
                .bind(1_700_000_000_000_i64)
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::query("INSERT INTO public.iam_members(company_id,user_id,status) VALUES('company','org-approver','active')")
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::query("INSERT INTO public.assignments(id,company_id,user_id,role,scope_kind,scope_node_id) VALUES(3,'company','org-approver','organization.manage','holding','holding-1')")
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::query("INSERT INTO public.assignments(id,company_id,user_id,role,scope_kind,scope_node_id) VALUES(4,'company','org-approver','managers','holding','holding-1')")
                .execute(&mut conn)
                .await
                .unwrap();
            let gdoc1 = pg345_gained_document(1);
            let gdoc2 = pg345_gained_document(2);
            let grec1 = WorkspaceRevisionRecord {
                document: gdoc1.clone(),
                created_by: "editor-1".to_owned(),
                created_at: 1_700_000_000_000,
            };
            let grec2 = WorkspaceRevisionRecord {
                document: gdoc2.clone(),
                created_by: "editor-1".to_owned(),
                created_at: 1_700_000_000_000,
            };
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                assert_eq!(
                    adapter.insert_revision(&grec1, &approved).await.unwrap(),
                    WorkspaceRevisionInsert::Inserted
                );
                assert_eq!(
                    adapter.insert_revision(&grec2, &approved).await.unwrap(),
                    WorkspaceRevisionInsert::Inserted
                );
                adapter
                    .publish(&pg345_request(
                        &gdoc1,
                        pg345_decision(&gdoc1, &gdoc1, &gained_published),
                        0,
                        1_700_000_103_000,
                    ))
                    .await
                    .unwrap();
            }
            tx.commit().await.unwrap();
            let mut stale_gained = pg345_request(
                &gdoc2,
                pg345_gained_decision(&gdoc1, &gdoc2, &gained_published, &gained_published, "org-approver"),
                1,
                1_700_000_104_000,
            );
            stale_gained.actor_id = "org-approver".to_owned();
            sqlx::query("INSERT INTO public.supplementary_menu_pending_review(company_id,menu_id,draft_version,definition_json,gate_json,actor_id,decision,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$8)")
                .bind("company")
                .bind("menu-gained")
                .bind(2_i64)
                .bind(serde_json::to_value(&gained_widened).unwrap())
                .bind(serde_json::json!({}))
                .bind("editor-1")
                .bind("pending")
                .bind(1_700_000_103_500_i64)
                .execute(&mut conn)
                .await
                .unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                let err = adapter.publish(&stale_gained).await.unwrap_err();
                assert_eq!(code(&err), "WORKSPACE_IMPACT_STALE_DECISION");
            }
            tx.rollback().await.unwrap();
            let mut unwidened_gained = pg345_request(
                &gdoc2,
                pg345_gained_decision(&gdoc1, &gdoc2, &gained_published, &gained_widened, "org-approver"),
                1,
                1_700_000_105_000,
            );
            unwidened_gained.actor_id = "org-approver".to_owned();
            unwidened_gained.decision.widened_permissions = false;
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                let err = adapter.publish(&unwidened_gained).await.unwrap_err();
                assert_eq!(code(&err), "WORKSPACE_IMPACT_STALE_DECISION");
            }
            tx.rollback().await.unwrap();
            let mut unauthorized_gained = pg345_request(
                &gdoc2,
                pg345_gained_decision(&gdoc1, &gdoc2, &gained_published, &gained_widened, "approver-1"),
                1,
                1_700_000_106_000,
            );
            unauthorized_gained.actor_id = "approver-1".to_owned();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                let err = adapter.publish(&unauthorized_gained).await.unwrap_err();
                assert_eq!(code(&err), "WORKSPACE_REVISION_NOT_AUTHORIZED");
                let pointer = adapter.active("company", "workspace-gained").await.unwrap().unwrap();
                assert_eq!(pointer.version, 1);
                assert_eq!(pointer.pointer_version, 1);
            }
            tx.rollback().await.unwrap();
            let mut authorized_gained = pg345_request(
                &gdoc2,
                pg345_gained_decision(&gdoc1, &gdoc2, &gained_published, &gained_widened, "org-approver"),
                1,
                1_700_000_107_000,
            );
            authorized_gained.actor_id = "org-approver".to_owned();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                adapter.publish(&authorized_gained).await.unwrap();
                let pointer = adapter.active("company", "workspace-gained").await.unwrap().unwrap();
                assert_eq!(pointer.version, 2);
                assert_eq!(pointer.pointer_version, 2);
            }
            tx.commit().await.unwrap();
            let consumed: i64 = sqlx::query_scalar("SELECT count(*) FROM public.workspace_document_activation_grants WHERE workspace_id='workspace-gained' AND candidate_version=2 AND consumed_at IS NOT NULL")
                .fetch_one(&mut conn)
                .await
                .unwrap();
            assert_eq!(consumed, 1);
            let immutable_update = sqlx::query("UPDATE public.workspace_document_revisions SET created_at=created_at WHERE workspace_id='workspace-gained' AND version=1")
                .execute(&mut conn)
                .await
                .unwrap_err();
            let db = immutable_update.as_database_error().expect("database error");
            assert_eq!(db.code().as_deref(), Some("23514"));
            assert!(db.message().contains("WORKSPACE_DOCUMENT_REVISION_IMMUTABLE"));
            let immutable_delete = sqlx::query("DELETE FROM public.workspace_document_revisions WHERE workspace_id='workspace-gained' AND version=1")
                .execute(&mut conn)
                .await
                .unwrap_err();
            let db = immutable_delete.as_database_error().expect("database error");
            assert_eq!(db.code().as_deref(), Some("23514"));
            assert!(db.message().contains("WORKSPACE_DOCUMENT_REVISION_IMMUTABLE"));
            let grant_sql = "INSERT INTO public.workspace_document_activation_grants(grant_id,company_id,workspace_id,menu_id,candidate_version,candidate_hash,baseline_version,baseline_hash,menu_hash,actor_id,expected_pointer_version,granted_at,expires_at) VALUES($1,'company','workspace-gained','menu-gained',2,$2,1,$3,$4,$5,2,1700000200000,1700000500000)";
            let bad_hash = sqlx::query(grant_sql)
                .bind("gained-bad-hash")
                .bind("a".repeat(64))
                .bind(gdoc1.content_hash())
                .bind(gdoc2.content_hash())
                .bind("org-approver")
                .execute(&mut conn)
                .await
                .unwrap_err();
            let db = bad_hash.as_database_error().expect("database error");
            assert_eq!(db.code().as_deref(), Some("23514"));
            assert!(db.message().contains("WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH"));
            let same_actor = sqlx::query(grant_sql)
                .bind("gained-same-actor")
                .bind(gdoc2.content_hash())
                .bind(gdoc1.content_hash())
                .bind(gdoc2.content_hash())
                .bind("editor-1")
                .execute(&mut conn)
                .await
                .unwrap_err();
            let db = same_actor.as_database_error().expect("database error");
            assert_eq!(db.code().as_deref(), Some("23514"));
            assert!(db.message().contains("WORKSPACE_DOCUMENT_GRANT_SAME_ACTOR"));
            let inactive = sqlx::query(grant_sql)
                .bind("gained-inactive")
                .bind(gdoc2.content_hash())
                .bind(gdoc1.content_hash())
                .bind(gdoc2.content_hash())
                .bind("ghost-1")
                .execute(&mut conn)
                .await
                .unwrap_err();
            let db = inactive.as_database_error().expect("database error");
            assert_eq!(db.code().as_deref(), Some("23514"));
            assert!(db.message().contains("WORKSPACE_DOCUMENT_GRANT_PRINCIPAL_INACTIVE"));
            let cas_skip = sqlx::query("UPDATE public.workspace_document_active SET pointer_version=9 WHERE workspace_id='workspace-gained'")
                .execute(&mut conn)
                .await
                .unwrap_err();
            let db = cas_skip.as_database_error().expect("database error");
            assert_eq!(db.code().as_deref(), Some("23514"));
            assert!(db.message().contains("WORKSPACE_DOCUMENT_ACTIVE_CAS_INVALID"));
            let grant_required = sqlx::query("UPDATE public.workspace_document_active SET version=1,pointer_version=3,updated_at=1700000300000 WHERE workspace_id='workspace-gained'")
                .execute(&mut conn)
                .await
                .unwrap_err();
            let db = grant_required.as_database_error().expect("database error");
            assert_eq!(db.code().as_deref(), Some("23514"));
            assert!(db.message().contains("WORKSPACE_DOCUMENT_ACTIVE_GRANT_REQUIRED"));
            let grant_update = sqlx::query("UPDATE public.workspace_document_activation_grants SET menu_hash=$1 WHERE workspace_id='workspace-gained' AND candidate_version=2")
                .bind("b".repeat(64))
                .execute(&mut conn)
                .await
                .unwrap_err();
            let db = grant_update.as_database_error().expect("database error");
            assert_eq!(db.code().as_deref(), Some("23514"));
            assert!(db.message().contains("WORKSPACE_DOCUMENT_GRANT_UPDATE_INVALID"));
            let grant_delete = sqlx::query("DELETE FROM public.workspace_document_activation_grants WHERE workspace_id='workspace-gained'")
                .execute(&mut conn)
                .await
                .unwrap_err();
            let db = grant_delete.as_database_error().expect("database error");
            assert_eq!(db.code().as_deref(), Some("23514"));
            assert!(db.message().contains("WORKSPACE_DOCUMENT_GRANT_DELETE_FORBIDDEN"));
            let active_delete = sqlx::query("DELETE FROM public.workspace_document_active WHERE workspace_id='workspace-gained'")
                .execute(&mut conn)
                .await
                .unwrap_err();
            let db = active_delete.as_database_error().expect("database error");
            assert_eq!(db.code().as_deref(), Some("23514"));
            assert!(db.message().contains("WORKSPACE_DOCUMENT_ACTIVE_DELETE_FORBIDDEN"));
            let stripped: Value = sqlx::query_scalar("SELECT public.workspace_document_strip_presentation($1::jsonb, false)")
                .bind(serde_json::json!({"title": "T", "label": "L", "text": "X", "keep": 1, "props": {"label": "P", "text": "kept", "note": "N"}, "pages": [{"label": "Page", "props": {"label": "Inner", "text": "kept-inner"}}]}))
                .fetch_one(&mut conn)
                .await
                .unwrap();
            assert_eq!(
                stripped,
                serde_json::json!({"keep": 1, "props": {"text": "kept", "note": "N"}, "pages": [{"props": {"text": "kept-inner"}}]})
            );
            conn.close().await.unwrap();
        })
        .await;
        pg345_drop(&options, &name).await;
        if let Err(error) = run {
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            panic!("pg345 revision scenario cancelled");
        }
    }

    #[tokio::test]
    #[ignore = "requires ERPX_TEST_ADMIN_URL loopback disposable database"]
    async fn pg345_promote_draft_insert_replay_and_guards() {
        let options = pg345_admin_options();
        let (name, conn) = pg345_database(&options).await;
        let run = tokio::spawn(async move {
            let mut conn = conn;
            let menu = pg345_menu();
            let definition = serde_json::to_value(&menu).unwrap();
            sqlx::query("INSERT INTO public.supplementary_menu_published(company_id,menu_id,version,state,definition_json,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$6)")
                .bind("company").bind("menu-shift-record").bind(1_i64).bind("published")
                .bind(&definition).bind(1_700_000_000_000_i64)
                .execute(&mut conn).await.unwrap();
            for (id, user) in [(1_i64, "editor-1"), (2_i64, "approver-1")] {
                sqlx::query("INSERT INTO public.iam_members(company_id,user_id,status) VALUES('company',$1,'active')")
                    .bind(user).execute(&mut conn).await.unwrap();
                sqlx::query("INSERT INTO public.assignments(id,company_id,user_id,role,scope_kind,scope_node_id) VALUES($1,'company',$2,'staff','holding','holding-1')")
                    .bind(id).bind(user).execute(&mut conn).await.unwrap();
            }
            let approved: BTreeSet<String> = BTreeSet::from(["shift.note".to_owned()]);
            let mut draft_doc = document(1);
            draft_doc.state = MenuDefinitionState::Draft;
            let draft = WorkspaceRevisionRecord {
                document: draft_doc.clone(),
                created_by: "editor-1".to_owned(),
                created_at: 1_700_000_000_000,
            };
            let mut tx = conn.begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE").await.unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                assert_eq!(adapter.insert_revision(&draft, &approved).await.unwrap(), WorkspaceRevisionInsert::Inserted);
            }
            tx.commit().await.unwrap();

            let promoted = promoted_document(&draft_doc, 2);
            let promote_req = |expected_pointer_version: i64| WorkspacePromoteRequest {
                company_id: "company".to_owned(),
                workspace_id: "workspace-shift".to_owned(),
                draft_version: 1,
                expected_draft_hash: draft_doc.content_hash(),
                expected_pointer_version,
                decision: pg345_decision(&promoted, &promoted, &menu),
                actor_id: "approver-1".to_owned(),
                now: 1_700_000_100_000,
                approved_fields: approved.clone(),
            };

            let mut tx = conn.begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE").await.unwrap();
            let first = {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                adapter.promote_draft(&promote_req(0)).await.unwrap()
            };
            assert_eq!(first.insert, WorkspaceRevisionInsert::Inserted);
            assert_eq!(first.revision.document, promoted);
            tx.commit().await.unwrap();

            let mut tx = conn.begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE").await.unwrap();
            let (read, replay) = {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                let read = adapter.revision("company", "workspace-shift", 2).await.unwrap();
                let replay = adapter.promote_draft(&promote_req(1)).await.unwrap();
                (read, replay)
            };
            assert_eq!(read, Some(first.revision.clone()));
            assert_eq!(replay.insert, WorkspaceRevisionInsert::Replayed);
            assert_eq!(replay.revision.document, promoted);
            let clones: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM public.workspace_document_revisions WHERE company_id='company' AND workspace_id='workspace-shift' AND state='published'",
            ).fetch_one(&mut *tx).await.unwrap();
            assert_eq!(clones, 1);
            tx.rollback().await.unwrap();

            let mut tx = conn.begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE").await.unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                let mut self_req = promote_req(1);
                self_req.actor_id = "editor-1".to_owned();
                self_req.decision.actor_id = Some("editor-1".to_owned());
                assert_eq!(code(&adapter.promote_draft(&self_req).await.unwrap_err()), "WORKSPACE_REVISION_NOT_AUTHORIZED");
            }
            tx.rollback().await.unwrap();

            let mut tx = conn.begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE").await.unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                let mut stale_req = promote_req(1);
                stale_req.expected_draft_hash = promoted.content_hash();
                assert_eq!(code(&adapter.promote_draft(&stale_req).await.unwrap_err()), "WORKSPACE_REVISION_STALE_DRAFT");
                assert_eq!(code(&adapter.promote_draft(&promote_req(0)).await.unwrap_err()), "WORKSPACE_REVISION_STALE_POINTER");
            }
            tx.rollback().await.unwrap();
            conn
        });
        let mut conn = run.await.unwrap();
        conn.close().await.unwrap();
        pg345_drop(&options, &name).await;
    }

    #[tokio::test]
    #[ignore = "requires ERPX_TEST_ADMIN_URL loopback disposable database"]
    async fn pg345_promote_replay_beyond_1024_window() {
        let options = pg345_admin_options();
        let (name, conn) = pg345_database(&options).await;
        let run = tokio::spawn(async move {
            let mut conn = conn;
            let menu = pg345_menu();
            let definition = serde_json::to_value(&menu).unwrap();
            sqlx::query("INSERT INTO public.supplementary_menu_published(company_id,menu_id,version,state,definition_json,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$6)")
                .bind("company").bind("menu-shift-record").bind(1_i64).bind("published")
                .bind(&definition).bind(1_700_000_000_000_i64)
                .execute(&mut conn).await.unwrap();
            for (id, user) in [(1_i64, "editor-1"), (2_i64, "approver-1")] {
                sqlx::query("INSERT INTO public.iam_members(company_id,user_id,status) VALUES('company',$1,'active')")
                    .bind(user).execute(&mut conn).await.unwrap();
                sqlx::query("INSERT INTO public.assignments(id,company_id,user_id,role,scope_kind,scope_node_id) VALUES($1,'company',$2,'staff','holding','holding-1')")
                    .bind(id).bind(user).execute(&mut conn).await.unwrap();
            }
            let approved: BTreeSet<String> = BTreeSet::from(["shift.note".to_owned()]);
            let mut draft_doc = document(1);
            draft_doc.state = MenuDefinitionState::Draft;
            let draft = WorkspaceRevisionRecord {
                document: draft_doc.clone(),
                created_by: "editor-1".to_owned(),
                created_at: 1_700_000_000_000,
            };
            let mut tx = conn.begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE").await.unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                adapter.insert_revision(&draft, &approved).await.unwrap();
            }
            tx.commit().await.unwrap();
            let promoted = promoted_document(&draft_doc, 2);
            let req = WorkspacePromoteRequest {
                company_id: "company".to_owned(),
                workspace_id: "workspace-shift".to_owned(),
                draft_version: 1,
                expected_draft_hash: draft_doc.content_hash(),
                expected_pointer_version: 0,
                decision: pg345_decision(&promoted, &promoted, &menu),
                actor_id: "approver-1".to_owned(),
                now: 1_700_000_100_000,
                approved_fields: approved.clone(),
            };
            let mut tx = conn.begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE").await.unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                assert_eq!(adapter.promote_draft(&req).await.unwrap().insert, WorkspaceRevisionInsert::Inserted);
            }
            tx.commit().await.unwrap();

            let mut tx = conn.begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE").await.unwrap();
            {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                for version in 3..=1026_i64 {
                    let mut filler = document(version);
                    filler.title = format!("Filler {version}");
                    let record = WorkspaceRevisionRecord { document: filler, created_by: "editor-1".to_owned(), created_at: 1_700_000_000_000 };
                    adapter.insert_revision(&record, &approved).await.unwrap();
                }
            }
            tx.commit().await.unwrap();

            let mut replay_req = req.clone();
            replay_req.expected_pointer_version = 1;
            let mut tx = conn.begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE").await.unwrap();
            let replay = {
                let mut adapter = PgWorkspaceRevision::new(&mut *tx);
                adapter.promote_draft(&replay_req).await.unwrap()
            };
            assert_eq!(replay.insert, WorkspaceRevisionInsert::Replayed);
            assert_eq!(replay.revision.document.version, 2);
            tx.rollback().await.unwrap();
            conn
        });
        let mut conn = run.await.unwrap();
        conn.close().await.unwrap();
        pg345_drop(&options, &name).await;
    }
}
