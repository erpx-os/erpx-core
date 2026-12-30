//! Composition port for social-draft attachment authorization.
//!
//! Files owns only the target routing, `editable` selection and scope
//! projection in `crate::domain::social_draft_policy`; the
//! Collaboration owner owns the whole access decision. The TypeScript
//! seam is the thick owner fn
//! `socialUploadOwner(actor, id, editable)` (wired in
//! `adapters/attachments/policy.ts` to
//! `@erpx/collaboration-server/public/social-home-read`), which runs
//! two stages in order on the caller's connection:
//!
//! 1. `createSocialUploadRead.socialUploadOwner`
//!    (`modules/collaboration/.../application/social-home.ts`): read the
//!    draft (`social_upload_draft` plan, binds `[id, companyId]`);
//!    missing -> 404 `DRAFT_NOT_FOUND` "Draft unavailable.", cancelled
//!    -> 404 `DRAFT_NOT_FOUND` "Upload draft unavailable.". Edit-post
//!    drafts first call `readablePost` (404 `POST_NOT_FOUND` "This post
//!    is unavailable."), then for edits require the draft and post
//!    author to be the actor, no saved edit version, post kind `team`
//!    and no linked module (403 `POST_AUTHOR_REQUIRED`), and the post
//!    version to still equal `edit_post_version` (409 `POST_CHANGED`).
//!    Comment drafts: edits require the author and no published
//!    comment (403 `DRAFT_LOCKED` "This comment no longer accepts
//!    images.") plus a readable parent post; reads of a published
//!    comment require a readable parent and a still-published comment
//!    (`social_upload_published_comment` plan, binds
//!    `[published_comment_id, comment_parent_post_id]`) else 404
//!    `COMMENT_UNAVAILABLE`; reads of a still-private comment draft by
//!    a non-author -> 404 `DRAFT_NOT_FOUND` "Upload draft unavailable.".
//!    Plain drafts: edits (and reads of unpublished drafts) require
//!    the author and no published post (403 `DRAFT_LOCKED` "Only the
//!    author can edit an unpublished draft."); reads of a published
//!    plain draft require a readable published post.
//! 2. `requireWorkSocialDraftRead`
//!    (`modules/collaboration/.../adapters/work-social-draft-policy.ts`):
//!    re-read the draft target (`work_social_draft_target` plan, binds
//!    `[id, companyId]`; missing -> 404 `DRAFT_NOT_FOUND`), map the
//!    read purpose (`history` for reads, `settle-existing` for comment
//!    edits, otherwise `new-work` — see
//!    `social_draft_read_purpose`), resolve actual sources, fence the
//!    current actor (`work_social_draft_policy_current` plan plus the
//!    work-context/IAM current-authority guards; changed -> 403
//!    `WORK_SOCIAL_AUTHORITY_CHANGED`), check purchased capabilities
//!    for the mapped purpose, check PMS source purchase scopes, and
//!    finally require the linked post (`comment_parent_post_id` ??
//!    `edit_post_id` ?? `published_post_id`) to stay readable
//!    (`POST_NOT_FOUND`).
//!
//! The port below mirrors that fn's exact inputs (selected-work actor
//! facts + target + purpose + `editable`) and its relevant output
//! (the proven Company/Branch/Department/version draft row); every
//! denial above is an `Err` from the port with its exact code/message,
//! propagated unchanged. Registered plans live in
//! `erpx_collaboration_server` (`social_upload_draft`,
//! `social_upload_published_comment`, `social_source_published_post`
//! / `social_source_published_post_with_assignment`,
//! `work_social_draft_target` in its `notification_statement` table);
//! composition supplies the implementation on the caller's
//! already-open connection, retaining the full retained `WorkContext`
//! (including the authority/IAM snapshots the current-actor fence
//! guards bind) captured per request. This module executes no SQL of
//! its own and never depends on composition or Collaboration types.
use crate::domain::social_draft_policy::{
    Operation, SocialDraftActor, SocialDraftFacts, SocialDraftScope, social_draft_editable,
    social_draft_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Owner query for the Social upload guard, mirroring the TypeScript
/// `socialUploadOwner(actor, id, editable)` inputs the Files branch
/// supplies: the selected-work actor facts, the target id, the
/// registered purpose being authorized, and the operation-derived
/// `editable` flag (`operation !== "read"`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocialDraftQuery {
    pub target_id: String,
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub purpose_key: String,
    pub editable: bool,
}

/// Build the upload-guard query for one call. Pure: `editable` is the
/// operation's edit flag, exactly as in TypeScript.
pub fn social_draft_query(
    actor: &SocialDraftActor,
    target_id: &str,
    purpose_key: &str,
    operation: Operation,
) -> SocialDraftQuery {
    SocialDraftQuery {
        target_id: target_id.to_owned(),
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        purpose_key: purpose_key.to_owned(),
        editable: social_draft_editable(operation),
    }
}

/// Social upload-owner read (TypeScript `socialUploadOwner`). The
/// implementation runs the retained two-stage owner order on the
/// caller's connection — draft state/author/edit guards with readable
/// -post and published-comment checks, then the work-social authority
/// re-check (current actor, purchased capabilities, PMS scopes,
/// linked-post readability) — and returns the proven draft row, or
/// the owner's exact denial unchanged. There is no
/// missing-row/`None` outcome: the owner fn throws instead of
/// returning null, and the port mirrors that.
pub type SocialDraftFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait SocialDraftFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_social_upload_owner<'a>(
        &'a mut self,
        query: &'a SocialDraftQuery,
    ) -> SocialDraftFactsReadFuture<'a, SocialDraftFacts, E>;
}

/// Authorize one social-draft attachment target, mirroring the
/// `social_draft` branch of the TypeScript `authorizeAttachmentTarget`.
/// Returns `Ok(None)` for any target type outside `social_draft` so
/// the caller can fall through to the next branch. Otherwise the
/// owner upload guard runs first and its denials propagate unchanged;
/// on allow the proven draft row projects onto the Files scope.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_social_draft_attachment_target<E, F>(
    facts: &mut F,
    actor: &SocialDraftActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<SocialDraftScope>, E>
where
    E: From<BusinessError>,
    F: SocialDraftFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let query = social_draft_query(actor, target_id, purpose_key, operation);
    let row = facts.read_social_upload_owner(&query).await?;
    Ok(Some(social_draft_scope(operation, &row)))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::social_draft_policy::{SocialDraftFactsPort};
    use sqlx::PgConnection;
    use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
    use crate::domain::social_draft_policy::SocialDraftFacts;
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub port records every read so tests can prove routing,
    /// editable selection, and unchanged owner-error propagation
    /// without a database.
    struct Stub {
        row: Result<SocialDraftFacts, BusinessError>,
        reads: AtomicUsize,
    }

    impl Stub {
        fn new() -> Self {
            Self {
                row: Ok(SocialDraftFacts {
                    company_id: "company".into(),
                    branch_id: Some("branch-1".into()),
                    department_id: None,
                    version: 4,
                }),
                reads: AtomicUsize::new(0),
            }
        }
    }

    impl SocialDraftFactsPort for Stub {
        fn read_social_upload_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            query: &'a SocialDraftQuery,
        ) -> PgWorkFuture<'a, SocialDraftFacts, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(query.target_id, "draft-1");
                assert_eq!(query.user_id, "user-1");
                assert_eq!(query.company_id, "company");
                assert_eq!(query.assignment_id, "assignment-1");
                assert_eq!(query.role, "employee");
                assert_eq!(query.branch_id, Some("branch-1".into()));
                assert_eq!(query.department_id, Some("dept-1".into()));
                assert_eq!(query.purpose_key, "post_image");
                match &self.row {
                    Ok(row) => Ok(row.clone()),
                    Err(error) => Err(PgTransactionError::Business(error.clone())),
                }
            })
        }
    }

    fn actor() -> SocialDraftActor {
        SocialDraftActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            assignment_id: "assignment-1".into(),
            role: "employee".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
        }
    }

    #[test]
    fn query_carries_actor_identity_and_editable_selection() {
        let read = social_draft_query(&actor(), "draft-1", "post_image", Operation::Read);
        assert_eq!(read.target_id, "draft-1");
        assert_eq!(read.user_id, "user-1");
        assert_eq!(read.company_id, "company");
        assert_eq!(read.assignment_id, "assignment-1");
        assert_eq!(read.role, "employee");
        assert_eq!(read.branch_id, Some("branch-1".into()));
        assert_eq!(read.department_id, Some("dept-1".into()));
        assert_eq!(read.purpose_key, "post_image");
        assert!(!read.editable);
        let bind = social_draft_query(&actor(), "draft-1", "post_image", Operation::Bind);
        assert!(bind.editable);
        let publish = social_draft_query(&actor(), "draft-1", "post_image", Operation::Publish);
        assert!(publish.editable);
    }

    fn denied(code: &'static str) -> BusinessError {
        BusinessError::new(FailureKind::Forbidden, code, "owner denial")
    }

    // The stub port never touches the connection, so the authorize
    // routing/propagation proofs run on a leased fixture database
    // handle (skipped when no test admin URL is configured, like
    // every other DB-gated proof in this crate).
    use super::fixture;

    #[tokio::test]
    async fn authorize_routing_editable_and_owner_error_propagation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = Stub::new();

            // Outside the family: falls through without any read. The
            // portal-collaboration `social_post` target in particular
            // must never be widened into this branch.
            let scope = authorize_social_draft_attachment_target(&mut stub.bind_social_draft_facts(&mut connection),
                &actor(),
                "social_post",
                "post_image",
                "draft-1",
                Operation::Read,
                )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Happy read: query carries editable=false (asserted in
            // the stub), scope echoes the proven draft row.
            let scope = authorize_social_draft_attachment_target(&mut stub.bind_social_draft_facts(&mut connection),
                &actor(),
                "social_draft",
                "post_image",
                "draft-1",
                Operation::Read,
                )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(scope.department_id, None);
            assert_eq!(scope.version, 4);
            assert!(!scope.editable);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 1);

            // Owner denials propagate unchanged (exact code).
            let stub = Stub {
                row: Err(denied("DRAFT_LOCKED")),
                reads: AtomicUsize::new(0),
            };
            let error = authorize_social_draft_attachment_target(&mut stub.bind_social_draft_facts(&mut connection),
                &actor(),
                "social_draft",
                "post_image",
                "draft-1",
                Operation::Bind,
                )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "DRAFT_LOCKED");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            assert_eq!(stub.reads.load(Ordering::SeqCst), 1);
        })
        .await;
    }
}
