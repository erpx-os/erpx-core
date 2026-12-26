//! Application for the generic attachment links-by-set read.
//!
//! The use case opens no transaction and reads no HTTP request. Composition
//! supplies the verified reader and the owning-record authority on its own
//! connection (the `FilesBackend.list` pattern); this module loads the exact
//! Company-scoped set facts, hides missing, cross-Company and non-visible
//! draft sets as `ATTACHMENT_SET_NOT_FOUND`, authorizes the owning record,
//! and only then reads the bounded link rows. An owner denial aborts the
//! complete read; rows are never skipped or partially returned.
use crate::adapters::native_r3_link_set::{LinkRow, MAX_LINKS, valid_set_id};
use crate::domain::attachment_read::{
    AttachmentReader, AttachmentTarget, AttachmentTargetScope, require_current,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

pub type Error = PgTransactionError<BusinessError>;

/// Persisted Files set facts needed for visibility and authorization. This
/// grants no read authority; the composition port decides that.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkSetTargetFacts {
    pub target_type: String,
    pub target_id: String,
    pub purpose_key: String,
    pub component_kind: String,
    pub state: String,
    pub created_by: String,
}

/// Composition-owned ports. All SQL stays in the Files Postgres adapter; the
/// record authority remains with the owning business owner.
pub trait LinkSetPorts: Send + Sync {
    fn authorize_target<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError>;

    /// Exact Company-scoped set facts. `None` covers both an absent set and a
    /// set in another Company, so cross-Company existence stays hidden.
    fn read_target<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        set_id: &'a str,
    ) -> PgWorkFuture<'a, Option<LinkSetTargetFacts>, BusinessError>;

    fn list_links<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        set_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<LinkRow>, BusinessError>;
}

fn set_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_SET_NOT_FOUND",
        "File set not found.",
    )
}

fn cross_company() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ATTACHMENT_CROSS_COMPANY",
        "Files cannot cross Companies.",
    )
}

fn invalid_projection() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_READ_INVALID",
        "The file metadata could not be read safely.",
    )
}

/// Draft sets are private to their creator, matching the list read visibility
/// rule. Leave review keeps its reviewer exception because the owner
/// authority checks that grant. Withdrawn and expired sets are never listed.
pub fn may_read_link_set(reader: &AttachmentReader, facts: &LinkSetTargetFacts) -> bool {
    match facts.state.as_str() {
        "bound" => true,
        "draft" => {
            facts.created_by == reader.user_id() || facts.target_type == "leave_request"
        }
        _ => false,
    }
}

/// Reject an invalid or oversized projection instead of returning it. The
/// rules mirror the list read link validation for the exact retained row.
pub fn validate_link_rows(rows: &[LinkRow], now: i64) -> Result<(), BusinessError> {
    if rows.len() > MAX_LINKS {
        return Err(invalid_projection());
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut previous: Option<(i64, &str)> = None;
    for row in rows {
        let bounded = |value: &str, maximum: usize| {
            !value.is_empty() && value.len() <= maximum && !value.chars().any(char::is_control)
        };
        if !bounded(&row.id, 200)
            || !bounded(&row.filename, 255)
            || !bounded(&row.media_type, 100)
            || !matches!(row.link_state.as_str(), "draft" | "bound" | "withdrawn" | "expired")
            || !matches!(
                row.source_state.as_deref(),
                None | Some(
                    "legacy_unscanned"
                        | "quarantined"
                        | "scanning"
                        | "available"
                        | "scan_error"
                        | "malware_rejected"
                        | "destroyed"
                )
            )
            || row
                .source_id
                .as_deref()
                .is_some_and(|value| !bounded(value, 200))
            || row.bytes.is_some_and(|value| value < 1)
            || row.created_at < 0
            || row.expires_at < row.created_at
            || row
                .caption
                .as_deref()
                .is_some_and(|value| value.len() > 1000 || value.chars().any(char::is_control))
            || row.bound_at.is_some_and(|value| value < 0 || value > now)
            || (row.link_state == "bound") != row.bound_at.is_some()
            || (row.source_id.is_some() && row.source_state.is_none())
            || !ids.insert(row.id.as_str())
        {
            return Err(invalid_projection());
        }
        // Persisted presentation order is `created_at, id`; a rewritten order
        // rejects instead of silently sorting owner evidence on the way out.
        if previous.is_some_and(|(created, id)| (row.created_at, row.id.as_str()) < (created, id))
        {
            return Err(invalid_projection());
        }
        previous = Some((row.created_at, row.id.as_str()));
    }
    Ok(())
}

/// Read one exact set's links under the reader's Company scope.
///
/// Order matters and mirrors the status read: current-context check, exact
/// Company-scoped facts, draft visibility (hidden sets never reach the owner
/// authority), owner authorization inside the caller's transaction, a second
/// current-context check, then the bounded rows.
pub async fn list_link_set<P: LinkSetPorts>(
    c: &mut PgConnection,
    ports: &P,
    reader: &AttachmentReader,
    set_id: &str,
    now: i64,
) -> Result<Vec<LinkRow>, Error> {
    require_current(reader, now)?;
    if !valid_set_id(set_id) {
        return Err(set_missing().into());
    }
    let company_id = reader.company_id().as_str().to_owned();
    let facts = ports
        .read_target(c, &company_id, set_id)
        .await?
        .ok_or_else(|| Error::from(set_missing()))?;
    if !may_read_link_set(reader, &facts) {
        return Err(set_missing().into());
    }
    let target = AttachmentTarget {
        target_type: &facts.target_type,
        target_id: &facts.target_id,
        purpose_key: &facts.purpose_key,
        component_kind: &facts.component_kind,
    };
    let scope = ports.authorize_target(c, reader, &target).await?;
    if scope.company_id != *reader.company_id() {
        return Err(cross_company().into());
    }
    require_current(reader, now)?;
    let rows = ports.list_links(c, &company_id, set_id).await?;
    validate_link_rows(&rows, now)?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;

    fn reader(user: &str) -> AttachmentReader {
        AttachmentReader::new(user, CompanyId::new("company").unwrap(), None, None, 10_000)
            .unwrap()
    }

    fn facts(state: &str, created_by: &str, target_type: &str) -> LinkSetTargetFacts {
        LinkSetTargetFacts {
            target_type: target_type.to_owned(),
            target_id: "rec-1".to_owned(),
            purpose_key: "evidence".to_owned(),
            component_kind: "record".to_owned(),
            state: state.to_owned(),
            created_by: created_by.to_owned(),
        }
    }

    fn row(id: &str, created_at: i64) -> LinkRow {
        LinkRow {
            id: id.to_owned(),
            source_id: Some(format!("src-{id}")),
            filename: "a.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: Some(10),
            source_state: Some("available".to_owned()),
            link_state: "bound".to_owned(),
            caption: None,
            preview_available: false,
            created_at,
            expires_at: created_at + 1,
            bound_at: Some(created_at),
        }
    }

    #[test]
    fn visibility_matrix_matches_list_read_rule() {
        let creator = reader("creator");
        let other = reader("other");
        let bound = facts("bound", "creator", "project");
        assert!(may_read_link_set(&creator, &bound));
        assert!(may_read_link_set(&other, &bound));

        let draft = facts("draft", "creator", "project");
        assert!(may_read_link_set(&creator, &draft));
        assert!(!may_read_link_set(&other, &draft));

        let leave_draft = facts("draft", "creator", "leave_request");
        assert!(may_read_link_set(&other, &leave_draft));

        for state in ["withdrawn", "expired"] {
            let hidden = facts(state, "creator", "project");
            assert!(!may_read_link_set(&creator, &hidden));
            assert!(!may_read_link_set(&other, &hidden));
        }
    }

    #[test]
    fn row_validation_accepts_exact_rows_and_rejects_projection_damage() {
        assert!(validate_link_rows(&[], 10).is_ok());
        assert!(validate_link_rows(&[row("l1", 1), row("l2", 2)], 10).is_ok());

        let over_limit: Vec<LinkRow> = (0..MAX_LINKS + 1).map(|i| row(&i.to_string(), 1)).collect();
        assert_eq!(
            validate_link_rows(&over_limit, 10).unwrap_err().code,
            "ATTACHMENT_READ_INVALID"
        );

        let mut damaged = row("l1", 1);
        damaged.filename = String::new();
        assert!(validate_link_rows(&[damaged], 10).is_err());

        let mut damaged = row("l1", 1);
        damaged.link_state = "bound".to_owned();
        damaged.bound_at = None;
        assert!(validate_link_rows(&[damaged], 10).is_err());

        let mut damaged = row("l1", 1);
        damaged.source_state = None;
        assert!(validate_link_rows(&[damaged], 10).is_err());

        // Rewritten presentation order rejects instead of sorting.
        assert!(validate_link_rows(&[row("l2", 2), row("l1", 1)], 10).is_err());
        assert!(validate_link_rows(&[row("l1", 1), row("l2", 1)], 10).is_ok());
        assert!(validate_link_rows(&[row("l2", 1), row("l1", 1)], 10).is_err());
        // Duplicate ids reject.
        assert!(validate_link_rows(&[row("l1", 1), row("l1", 2)], 10).is_err());
    }
}
