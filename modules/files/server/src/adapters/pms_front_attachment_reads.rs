//! Typed PMS-front attachment routing reads (S6), ported from the retained
//! TypeScript `pmsFrontAttachmentFacts` (`adapters/pms-front-attachment-facts.ts`)
//! backing `FrontPmsAttachmentRepository` in
//! `modules/pms/server/src/application/front-attachments.ts`:
//!
//! - `setTarget(id, companyId)` → `{target_type}` (kind
//!   `RD_PROJECT_ATTACHMENT_TARGET`),
//! - `linkSet(id, companyId)` → `{set_id}` (kind `RD_PMS_ATTACHMENT_LINK_SET`),
//! - `upload(id, companyId, userId)` → `{attachment_set_id, declared_bytes,
//!   media_type}` (kind `RD_PMS_UPLOAD_FACT`).
//!
//! Statements are the pinned owner reads in `domain/files_wave1b` (`$n`
//! form); this module executes them on the Holding pool or on the caller's
//! already-open unit and adds the three TS guards (`setAllowed`, link
//! existence, upload existence) as typed errors so the composition front
//! adapter binds facts, not SQL. Missing rows keep the TS `null` shape on
//! the plain reads; `attachment_set_id`/`media_type` stay `Option` because
//! the TS upload leg treats a falsy set id as not-found.

use crate::domain::files_wave1b::{
    RD_PMS_ATTACHMENT_LINK_SET, RD_PMS_UPLOAD_FACT, RD_PROJECT_ATTACHMENT_TARGET, sql,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Executor, PgConnection, Postgres, Row};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_FRONT_ATTACHMENT_FACTS_UNAVAILABLE",
        "The PMS front attachment facts service is unavailable.",
    )
}

fn set_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Hotel file set not found.",
    )
}

fn link_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Hotel file link not found.",
    )
}

fn upload_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "UPLOAD_NOT_FOUND",
        "Hotel upload not found.",
    )
}

/// PMS target types admitted by the front adapter (`target` enum in TS).
pub const PMS_TARGET_TYPES: [&str; 5] = [
    "pms_task",
    "pms_guest",
    "pms_reservation",
    "pms_stay",
    "pms_lost_property",
];

pub fn is_pms_target_type(target_type: &str) -> bool {
    PMS_TARGET_TYPES.contains(&target_type)
}

/// `setTarget` row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsSetTarget {
    pub target_type: String,
}

/// `linkSet` row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsLinkSet {
    pub set_id: String,
}

/// `upload` row. `attachment_set_id` is `None` until the intent is bound
/// to a set, matching the TS `!row?.attachment_set_id` not-found test.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsUploadFact {
    pub attachment_set_id: Option<String>,
    pub declared_bytes: i64,
    pub media_type: Option<String>,
}

fn set_target_sql() -> Result<&'static str, BusinessError> {
    sql(RD_PROJECT_ATTACHMENT_TARGET).ok_or_else(unavailable)
}

fn link_set_sql() -> Result<&'static str, BusinessError> {
    sql(RD_PMS_ATTACHMENT_LINK_SET).ok_or_else(unavailable)
}

fn upload_fact_sql() -> Result<&'static str, BusinessError> {
    sql(RD_PMS_UPLOAD_FACT).ok_or_else(unavailable)
}

async fn set_target_with<'c, E>(
    exec: E,
    id: &str,
    company_id: &str,
) -> Result<Option<PmsSetTarget>, BusinessError>
where
    E: Executor<'c, Database = Postgres>,
{
    let row = sqlx::query(set_target_sql()?)
        .bind(id)
        .bind(company_id)
        .fetch_optional(exec)
        .await
        .map_err(|_| unavailable())?;
    match row {
        Some(row) => Ok(Some(PmsSetTarget {
            target_type: row.try_get("target_type").map_err(|_| unavailable())?,
        })),
        None => Ok(None),
    }
}

async fn link_set_with<'c, E>(
    exec: E,
    id: &str,
    company_id: &str,
) -> Result<Option<PmsLinkSet>, BusinessError>
where
    E: Executor<'c, Database = Postgres>,
{
    let row = sqlx::query(link_set_sql()?)
        .bind(id)
        .bind(company_id)
        .fetch_optional(exec)
        .await
        .map_err(|_| unavailable())?;
    match row {
        Some(row) => Ok(Some(PmsLinkSet {
            set_id: row.try_get("set_id").map_err(|_| unavailable())?,
        })),
        None => Ok(None),
    }
}

async fn upload_fact_with<'c, E>(
    exec: E,
    id: &str,
    company_id: &str,
    user_id: &str,
) -> Result<Option<PmsUploadFact>, BusinessError>
where
    E: Executor<'c, Database = Postgres>,
{
    let row = sqlx::query(upload_fact_sql()?)
        .bind(id)
        .bind(company_id)
        .bind(user_id)
        .fetch_optional(exec)
        .await
        .map_err(|_| unavailable())?;
    match row {
        Some(row) => Ok(Some(PmsUploadFact {
            attachment_set_id: row
                .try_get("attachment_set_id")
                .map_err(|_| unavailable())?,
            declared_bytes: row
                .try_get("declared_bytes")
                .map_err(|_| unavailable())?,
            media_type: row.try_get("media_type").map_err(|_| unavailable())?,
        })),
        None => Ok(None),
    }
}

/// TS `setTarget`: attachment-set target fact by id within the company.
pub async fn pms_attachment_set_target(
    pool: &DatabasePool,
    id: &str,
    company_id: &str,
) -> Result<Option<PmsSetTarget>, BusinessError> {
    set_target_with(pool.raw(), id, company_id).await
}

/// The same read on the caller's already-open Holding unit.
pub async fn pms_attachment_set_target_on(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<PmsSetTarget>, BusinessError> {
    set_target_with(&mut *connection, id, company_id).await
}

/// TS `linkSet`: owning set id for a link within the company.
pub async fn pms_attachment_link_set(
    pool: &DatabasePool,
    id: &str,
    company_id: &str,
) -> Result<Option<PmsLinkSet>, BusinessError> {
    link_set_with(pool.raw(), id, company_id).await
}

/// The same read on the caller's already-open Holding unit.
pub async fn pms_attachment_link_set_on(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<PmsLinkSet>, BusinessError> {
    link_set_with(&mut *connection, id, company_id).await
}

/// TS `upload`: upload-intent fact by id, company and creator.
pub async fn pms_attachment_upload_fact(
    pool: &DatabasePool,
    id: &str,
    company_id: &str,
    user_id: &str,
) -> Result<Option<PmsUploadFact>, BusinessError> {
    upload_fact_with(pool.raw(), id, company_id, user_id).await
}

/// The same read on the caller's already-open Holding unit.
pub async fn pms_attachment_upload_fact_on(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
    user_id: &str,
) -> Result<Option<PmsUploadFact>, BusinessError> {
    upload_fact_with(&mut *connection, id, company_id, user_id).await
}

/// TS `setAllowed`: missing set or non-PMS target type is the same
/// `404 NOT_FOUND` ("Hotel file set not found.").
pub async fn require_pms_set_target(
    pool: &DatabasePool,
    id: &str,
    company_id: &str,
) -> Result<PmsSetTarget, BusinessError> {
    require_target(pms_attachment_set_target(pool, id, company_id).await?)
}

pub async fn require_pms_set_target_on(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<PmsSetTarget, BusinessError> {
    require_target(pms_attachment_set_target_on(connection, id, company_id).await?)
}

fn require_target(row: Option<PmsSetTarget>) -> Result<PmsSetTarget, BusinessError> {
    match row {
        Some(target) if is_pms_target_type(&target.target_type) => Ok(target),
        _ => Err(set_not_found()),
    }
}

/// TS link guard: missing link is `404 NOT_FOUND`
/// ("Hotel file link not found.").
pub async fn require_pms_link_set(
    pool: &DatabasePool,
    id: &str,
    company_id: &str,
) -> Result<PmsLinkSet, BusinessError> {
    pms_attachment_link_set(pool, id, company_id)
        .await?
        .ok_or_else(link_not_found)
}

pub async fn require_pms_link_set_on(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<PmsLinkSet, BusinessError> {
    pms_attachment_link_set_on(connection, id, company_id)
        .await?
        .ok_or_else(link_not_found)
}

/// TS upload guard: missing intent or unbound set is
/// `404 UPLOAD_NOT_FOUND` ("Hotel upload not found.").
pub async fn require_pms_upload_fact(
    pool: &DatabasePool,
    id: &str,
    company_id: &str,
    user_id: &str,
) -> Result<PmsUploadFact, BusinessError> {
    require_upload(pms_attachment_upload_fact(pool, id, company_id, user_id).await?)
}

pub async fn require_pms_upload_fact_on(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
    user_id: &str,
) -> Result<PmsUploadFact, BusinessError> {
    require_upload(pms_attachment_upload_fact_on(connection, id, company_id, user_id).await?)
}

fn require_upload(row: Option<PmsUploadFact>) -> Result<PmsUploadFact, BusinessError> {
    match row {
        Some(fact) if fact.attachment_set_id.is_some() => Ok(fact),
        _ => Err(upload_not_found()),
    }
}

/// Guarded link resolution in TS order: link existence first, then
/// `setAllowed` on the owning set. Returns `(link, set target)`.
pub async fn require_pms_link_and_set(
    pool: &DatabasePool,
    link_id: &str,
    company_id: &str,
) -> Result<(PmsLinkSet, PmsSetTarget), BusinessError> {
    let link = require_pms_link_set(pool, link_id, company_id).await?;
    let target = require_pms_set_target(pool, &link.set_id, company_id).await?;
    Ok((link, target))
}

pub async fn require_pms_link_and_set_on(
    connection: &mut PgConnection,
    link_id: &str,
    company_id: &str,
) -> Result<(PmsLinkSet, PmsSetTarget), BusinessError> {
    let link = require_pms_link_set_on(connection, link_id, company_id).await?;
    let target = require_pms_set_target_on(connection, &link.set_id, company_id).await?;
    Ok((link, target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_are_the_pinned_owner_reads() {
        assert_eq!(
            set_target_sql().unwrap(),
            "SELECT target_type FROM attachment_sets WHERE id=$1 AND company_id=$2"
        );
        assert_eq!(
            link_set_sql().unwrap(),
            "SELECT l.set_id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$1 AND s.company_id=$2"
        );
        assert_eq!(
            upload_fact_sql().unwrap(),
            "SELECT attachment_set_id,declared_bytes,media_type FROM upload_intents WHERE id=$1 AND company_id=$2 AND created_by=$3"
        );
    }

    #[test]
    fn pms_target_enum_mirrors_ts() {
        for ok in PMS_TARGET_TYPES {
            assert!(is_pms_target_type(ok), "{ok}");
        }
        for bad in ["", "project_task", "PMS_TASK", "pms_room "] {
            assert!(!is_pms_target_type(bad), "{bad:?}");
        }
    }

    #[test]
    fn target_guard_rejects_missing_and_non_pms() {
        assert!(require_target(None).is_err());
        assert_eq!(require_target(None).unwrap_err().code, "NOT_FOUND");
        let foreign = require_target(Some(PmsSetTarget {
            target_type: "project_task".to_owned(),
        }))
        .unwrap_err();
        assert_eq!(foreign.code, "NOT_FOUND");
        assert_eq!(foreign.message, "Hotel file set not found.");
        let ok = require_target(Some(PmsSetTarget {
            target_type: "pms_stay".to_owned(),
        }))
        .unwrap();
        assert_eq!(ok.target_type, "pms_stay");
    }

    #[test]
    fn upload_guard_requires_bound_set() {
        let missing = require_upload(None).unwrap_err();
        assert_eq!(missing.code, "UPLOAD_NOT_FOUND");
        let unbound = require_upload(Some(PmsUploadFact {
            attachment_set_id: None,
            declared_bytes: 10,
            media_type: Some("image/png".to_owned()),
        }))
        .unwrap_err();
        assert_eq!(unbound.code, "UPLOAD_NOT_FOUND");
        assert_eq!(unbound.message, "Hotel upload not found.");
        let ok = require_upload(Some(PmsUploadFact {
            attachment_set_id: Some("set-1".to_owned()),
            declared_bytes: 10,
            media_type: Some("image/png".to_owned()),
        }))
        .unwrap();
        assert_eq!(ok.attachment_set_id.as_deref(), Some("set-1"));
    }
}
