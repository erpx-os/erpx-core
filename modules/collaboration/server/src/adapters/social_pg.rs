//! Production owner unit for Social commands and reads.
//!
//! Composition supplies the selected Work scope and a record resolver that
//! delegates to Records and the owning module. This module verifies the current
//! assignment/principal on the caller's serializable connection, reads People
//! labels, stages the exact Social rows plus receipt/audit/outbox, and never
//! commits, retries or opens a new transaction.
use crate::adapters::command_ledger::{self, Error, fingerprint, source_changed};
use crate::adapters::social::{
    CurrentSocialEffects, FeedComment, FeedFilter, FeedPost, apply_plan, read_comment,
    read_comments, read_feed, read_post, read_stories, read_thread, retain_effects,
};
use crate::adapters::social_home::{SocialHomePolicy, SocialHomeSelection, read_home_posts, read_post_detail};
use crate::adapters::social_upload_files::{SocialUploadFilesPort, UnavailableSocialUploadFiles};
use crate::application::social::{Access, SocialUnit};
use crate::domain::social::{
    Change, CommentSnapshot, DraftSnapshot, FeedCursor, FollowTarget, HandoverAuthority,
    HandoverRecipientAuthority, HandoverSource, HandoverSourceAuthority, OwnerPlan, PostSnapshot,
    Receipt, SocialActor, comment_not_found, handover_bangkok_date, post_not_found,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, CompanyId, FailureKind, UserId,
};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type Unit = (String, i32, String, String);

pub type SocialRecordFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<String>, BusinessError>> + Send + 'a>>;

/// Cross-owner record label port. Composition binds it to Records and the
/// module owner; an absent port must fail rather than invent a mention label.
pub trait SocialRecordPort: Send {
    fn resolve_record<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        module: &'a str,
        id: &'a str,
    ) -> SocialRecordFuture<'a>;
}

/// Fail-closed resolver used when composition has not supplied a Records port.
pub struct UnavailableSocialRecords;

impl SocialRecordPort for UnavailableSocialRecords {
    fn resolve_record<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _module: &'a str,
        _id: &'a str,
    ) -> SocialRecordFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "SOCIAL_RECORD_PORT_UNAVAILABLE",
                "This record cannot be resolved by the native Social owner.",
            ))
        })
    }
}

/// Selected Work facts supplied by composition. The unit revalidates the
/// assignment and principal on every call; the boolean policy flags remain the
/// composition's current effective-IAM result.
#[derive(Clone, Debug)]
pub struct SocialScope {
    pub user_id: UserId,
    pub company_id: CompanyId,
    pub assignment_id: AssignmentId,
    pub assignment_version: i64,
    pub display_name: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub can_share_company: bool,
    pub can_moderate: bool,
    pub can_hide_posts: bool,
    pub now: i64,
}

impl SocialScope {
    pub fn new(
        company_id: impl Into<String>,
        user_id: impl Into<String>,
        assignment_id: impl Into<String>,
        display_name: impl Into<String>,
        now: i64,
    ) -> Result<Self, BusinessError> {
        let display_name = display_name.into();
        let user_id = UserId::new(user_id)?;
        Ok(Self {
            display_name: if display_name.trim().is_empty() {
                user_id.as_str().to_owned()
            } else {
                display_name
            },
            user_id,
            company_id: CompanyId::new(company_id)?,
            assignment_id: AssignmentId::new(assignment_id)?,
            assignment_version: 0,
            branch_id: None,
            department_id: None,
            can_share_company: false,
            can_moderate: false,
            can_hide_posts: false,
            now,
        })
    }

    pub fn branch(mut self, id: Option<&str>) -> Result<Self, BusinessError> {
        self.branch_id = id.filter(|value| !value.is_empty()).map(str::to_owned);
        Ok(self)
    }

    pub fn department(mut self, id: Option<&str>) -> Result<Self, BusinessError> {
        self.department_id = id.filter(|value| !value.is_empty()).map(str::to_owned);
        Ok(self)
    }

    pub fn assignment_version(mut self, version: i64) -> Self {
        self.assignment_version = version;
        self
    }

    pub fn share_company(mut self, allowed: bool) -> Self {
        self.can_share_company = allowed;
        self
    }

    pub fn moderate(mut self, allowed: bool) -> Self {
        self.can_moderate = allowed;
        self
    }

    pub fn hide_posts(mut self, allowed: bool) -> Self {
        self.can_hide_posts = allowed;
        self
    }

    pub fn actor(&self) -> SocialActor {
        SocialActor {
            user_id: self.user_id.as_str().to_owned(),
            display_name: self.display_name.clone(),
            company_id: self.company_id.as_str().to_owned(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
            can_share_company: self.can_share_company,
            can_moderate: self.can_moderate,
            can_hide_posts: self.can_hide_posts,
        }
    }
}

pub struct PgSocialUnit<'c> {
    connection: &'c mut PgConnection,
    scope: SocialScope,
    records: &'c mut dyn SocialRecordPort,
    uploads: Option<&'c mut dyn SocialUploadFilesPort>,
    key: CommandKey,
    actor: Option<SocialActor>,
    current: Option<CurrentSocialEffects>,
    unit: Option<Unit>,
    change: Option<Change>,
    request_fingerprint: Option<String>,
    receipt: Option<Receipt>,
    handover: Option<(String, Vec<String>, Vec<HandoverSource>, HandoverAuthority)>,
    before_apply: bool,
}

impl<'c> PgSocialUnit<'c> {
    /// The caller must already hold its serializable transaction, all common
    /// IAM/People/Records source locks and
    /// [`crate::adapters::social::lock_social_sources`].
    pub fn new(
        connection: &'c mut PgConnection,
        scope: SocialScope,
        key: CommandKey,
        records: &'c mut dyn SocialRecordPort,
    ) -> Self {
        Self {
            connection,
            scope,
            records,
            uploads: None,
            key,
            actor: None,
            current: None,
            unit: None,
            change: None,
            request_fingerprint: None,
            receipt: None,
            handover: None,
            before_apply: true,
        }
    }

    /// Bind the Files owner cleanup port used by canceled upload drafts.
    /// Composition supplies it; without it those commands fail closed.
    pub fn with_upload_files(mut self, uploads: &'c mut dyn SocialUploadFilesPort) -> Self {
        self.uploads = Some(uploads);
        self
    }

    /// Read-only composition convenience. No receipt or ledger row is written.
    pub fn read_only(
        connection: &'c mut PgConnection,
        scope: SocialScope,
        records: &'c mut dyn SocialRecordPort,
    ) -> Self {
        Self::new(
            connection,
            scope,
            CommandKey::new("social-read").expect("static read key"),
            records,
        )
    }

    async fn unit(&mut self) -> Result<Unit, Error> {
        command_ledger::require_serializable(self.connection, "SOCIAL_SERIALIZABLE_REQUIRED")
            .await?;
        if let Some(unit) = &self.unit {
            return Ok(unit.clone());
        }
        let unit = sqlx::query_as::<_, Unit>(
            "SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text",
        )
        .fetch_one(&mut *self.connection)
        .await?;
        self.unit = Some(unit.clone());
        Ok(unit)
    }

    async fn verify_authority(&mut self) -> Result<SocialActor, Error> {
        self.unit().await?;
        let row = sqlx::query(
            "SELECT a.version FROM assignments a \
             WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND a.revoked_at IS NULL \
             AND a.valid_from<=$4 AND a.valid_until>$4 \
             AND iam_assignment_active(a.id,$4) AND iam_principal_active(a.user_id,a.company_id,$4)",
        )
        .bind(self.scope.assignment_id.as_str())
        .bind(self.scope.company_id.as_str())
        .bind(self.scope.user_id.as_str())
        .bind(self.scope.now)
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(row) = row else {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "MEMBERSHIP_REQUIRED",
                "Current Company membership is required.",
            )
            .into());
        };
        let version: i64 = row.try_get(0)?;
        if self.scope.assignment_version > 0 && version != self.scope.assignment_version {
            return Err(source_changed(
                "SOCIAL_SOURCE_CHANGED",
                "Your selected assignment changed. Refresh and retry.",
            ));
        }
        let actor = self.scope.actor();
        self.actor = Some(actor.clone());
        Ok(actor)
    }

    fn operation(change: &Change) -> &'static str {
        match change {
            Change::PublishPost { .. } => "social.post.publish",
            Change::PublishComment { .. } => "social.comment.publish",
            Change::EditComment { .. } => "social.comment.edit",
            Change::TombstoneComment { .. } => "social.comment.remove",
            Change::SetReaction { .. } => "social.post.appreciate",
            Change::SetFollow {
                target: FollowTarget::Post,
                ..
            } => "social.post.follow",
            Change::SetFollow {
                target: FollowTarget::Topic,
                ..
            } => "social.topic.follow",
            Change::ReportPost { .. } => "social.post.report",
            Change::SavePostDraft { .. } => "social.draft.save",
            Change::PublishDraft { .. } => "social.draft.publish",
            Change::EditPost { .. } => "social.post.edit",
            Change::RetractPost { .. } => "social.post.retract",
            Change::CommentUploadCreate { .. } => "social.comment.upload.create",
            Change::CommentUploadCancel { .. } => "social.comment.upload.cancel",
            Change::PostEditUploadCreate { .. } => "social.post.edit-upload.create",
            Change::PostEditUploadCancel { .. } => "social.post.edit-upload.cancel",
            Change::ModeratePost { .. } => "social.post.hide",
            Change::PublishHandoverPost { .. } => "social.handover.publish",
            Change::CreateStory { .. } => "social.story.publish",
            Change::ArchiveStory { .. } => "social.story.archive",
        }
    }

    fn record_id(key: &CommandKey, change: &Change) -> Result<String, Error> {
        Ok(match change {
            Change::PublishPost { .. } => format!("post-{}", key.as_str()),
            Change::PublishComment { .. } => format!("comment-{}", key.as_str()),
            Change::EditComment { id, .. } | Change::TombstoneComment { id, .. } => id.clone(),
            Change::SetReaction { post_id, .. } => post_id.clone(),
            Change::SetFollow {
                target: FollowTarget::Post,
                target_id,
                ..
            } => target_id.clone(),
            Change::SetFollow {
                target: FollowTarget::Topic,
                target_id,
                ..
            } => crate::domain::social::normalize_tag(target_id)?,
            Change::ReportPost { post_id, .. } => post_id.clone(),
            Change::SavePostDraft { id, .. } => id
                .clone()
                .unwrap_or_else(|| format!("post-draft-{}", key.as_str())),
            Change::PublishDraft { id, .. } => format!("post-{id}"),
            Change::EditPost { id, .. } | Change::RetractPost { id, .. } => id.clone(),
            Change::CommentUploadCreate { .. } => format!("comment-upload-{}", key.as_str()),
            Change::CommentUploadCancel { id } | Change::PostEditUploadCancel { id } => id.clone(),
            Change::PostEditUploadCreate { .. } => format!("post-edit-upload-{}", key.as_str()),
            Change::ModeratePost { id } => id.clone(),
            Change::PublishHandoverPost { .. } => format!("post-post-draft-{}", key.as_str()),
            Change::CreateStory { .. } => format!("story-{}", key.as_str()),
            Change::ArchiveStory { id, .. } => id.clone(),
        })
    }

    /// Existing Company feed. The caller must have used the same transaction.
    pub async fn feed(
        &mut self,
        filter: FeedFilter,
        cursor: Option<&FeedCursor>,
        limit: usize,
    ) -> Result<Vec<FeedPost>, Error> {
        let actor = self.verify_authority().await?;
        read_feed(&mut *self.connection, &actor, filter, cursor, limit).await
    }

    /// Feed page plus the exact `has_more` flag expected by `SocialFeedData`.
    pub async fn feed_page(
        &mut self,
        filter: FeedFilter,
        cursor: Option<&FeedCursor>,
        limit: usize,
    ) -> Result<(Vec<FeedPost>, bool), Error> {
        let actor = self.verify_authority().await?;
        crate::adapters::social::read_feed_page(
            &mut *self.connection,
            &actor,
            filter,
            cursor,
            limit,
        )
        .await
    }

    pub async fn thread(&mut self, post_id: &str) -> Result<Vec<FeedPost>, Error> {
        let actor = self.verify_authority().await?;
        read_thread(&mut *self.connection, &actor, post_id).await
    }

    /// Rich cards for the Holding Home presenter. Composition supplies the
    /// source, purchase and attachment checks on this same transaction.
    pub async fn home_posts(
        &mut self,
        selection: SocialHomeSelection<'_>,
        policy: &mut dyn SocialHomePolicy,
    ) -> Result<Vec<Value>, Error> {
        self.verify_authority().await?;
        read_home_posts(self.connection, &self.scope, selection, policy).await
    }

    /// One readable post card for `GET /posts/{id}`, mirroring the retained
    /// `postView` projection (Thread selection, 20 comments) and its
    /// `POST_NOT_FOUND` guard. Composition supplies the page policy.
    pub async fn post_detail(
        &mut self,
        post_id: &str,
        policy: &mut dyn SocialHomePolicy,
    ) -> Result<Value, Error> {
        self.verify_authority().await?;
        read_post_detail(self.connection, &self.scope, post_id, policy).await
    }

    pub async fn comments(
        &mut self,
        post_id: &str,
        limit: usize,
    ) -> Result<Vec<FeedComment>, Error> {
        self.verify_authority().await?;
        read_comments(&mut *self.connection, post_id, limit).await
    }

    /// Paged comments plus their retained ancestors, with the same current
    /// post-readability guard as a feed read.
    pub async fn comments_page(
        &mut self,
        post_id: &str,
        cursor: Option<&FeedCursor>,
        limit: usize,
        history_limit: usize,
    ) -> Result<
        (
            Vec<crate::adapters::social::CommentPageRow>,
            Option<FeedCursor>,
        ),
        Error,
    > {
        let actor = self.verify_authority().await?;
        crate::adapters::social::read_comment_page(
            &mut *self.connection,
            &actor,
            post_id,
            cursor,
            limit,
            history_limit,
        )
        .await
    }

    /// Author-only revision history of one readable post.
    pub async fn revisions(
        &mut self,
        post_id: &str,
    ) -> Result<Vec<crate::adapters::social::RevisionRow>, Error> {
        let actor = self.verify_authority().await?;
        crate::adapters::social::read_revisions(&mut *self.connection, &actor, post_id).await
    }

    /// Published stories visible to the current actor, with the same
    /// authority verification as a feed read.
    pub async fn stories(
        &mut self,
    ) -> Result<Vec<crate::adapters::social::StoryRow>, Error> {
        let actor = self.verify_authority().await?;
        read_stories(&mut *self.connection, &actor).await
    }

    /// Staff-task versions for the handover view, with the same
    /// authority verification as a feed read.
    pub async fn handover_versions(
        &mut self,
        ids: &[String],
    ) -> Result<Vec<(String, i64)>, Error> {
        let actor = self.verify_authority().await?;
        crate::adapters::handover_view::read_handover_versions(
            &mut *self.connection,
            &actor.company_id,
            ids,
        )
        .await
    }

    pub async fn post(&mut self, id: &str) -> Result<Option<PostSnapshot>, Error> {
        read_post(&mut *self.connection, &self.scope.company_id, id).await
    }

    /// Resolve the current Operations/PMS authority facts on the caller's
    /// serializable connection. Every read is scoped to the selected Company
    /// and clock; no answer is inferred from a missing or foreign row.
    ///
    /// Parity with the retained Operations publish: a staff source is
    /// available only when the author can still read the task (creator,
    /// assignee, latest active delegate, project owner/member, approver or
    /// approval-step participant) and it is not a draft/cancelled task; a PMS
    /// source is available only when the author's pinned assignment reads the
    /// exact hotel record/transfer/correction kind in scope. Recipient
    /// eligibility excludes the author and applies the retained people-in-
    /// scope narrowing (active person+engagement in the author's
    /// branch/department) or the PMS recipient assignment rule; recipient
    /// access applies the same per-source participant/kind predicates.
    async fn resolve_handover_authority(
        &mut self,
        recipient_ids: &[String],
        sources: &[HandoverSource],
    ) -> Result<HandoverAuthority, Error> {
        self.unit().await?;
        let company = self.scope.company_id.as_str();
        let author = self.scope.user_id.as_str();
        let now = self.scope.now;
        let mut resolved_sources = Vec::with_capacity(sources.len());
        for source in sources {
            let (current_version, available, private) = match source.kind.as_str() {
                "staff_task" => {
                    let row = sqlx::query(
                        "SELECT t.version, \
                            CASE WHEN t.state NOT IN ('draft','cancelled') AND (\
                              iam_same_person(t.creator_user_id,$3,t.company_id) \
                              OR iam_same_person(t.assignee_user_id,$3,t.company_id) \
                              OR EXISTS(SELECT 1 FROM staff_task_delegations d \
                                WHERE d.task_id=t.id AND d.company_id=t.company_id AND d.status='active' \
                                AND d.starts_at<=$4 AND d.expires_at>$4 \
                                AND iam_same_person(d.delegate_user_id,$3,t.company_id) \
                                AND NOT EXISTS(SELECT 1 FROM staff_task_delegations newer \
                                  WHERE newer.task_id=t.id AND newer.company_id=t.company_id AND newer.status='active' \
                                  AND newer.starts_at<=$4 AND newer.expires_at>$4 \
                                  AND (newer.created_at,newer.id)>(d.created_at,d.id))) \
                              OR EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=t.project_id \
                                AND p.company_id=t.company_id AND iam_same_person(p.owner_user_id,$3,t.company_id)) \
                              OR EXISTS(SELECT 1 FROM staff_project_members pm WHERE pm.project_id=t.project_id AND pm.user_id=$3) \
                              OR EXISTS(SELECT 1 FROM erpx_json_each(t.start_approvers_json) WHERE value=$3) \
                              OR EXISTS(SELECT 1 FROM erpx_json_each(t.completion_approvers_json) WHERE value=$3) \
                              OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id \
                                WHERE ai.record_type='task' AND ai.record_id=t.id AND ai.company_id=t.company_id \
                                AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant \
                                  WHERE iam_same_person(participant.user_id,$3,ai.company_id)))) \
                            THEN 1 ELSE 0 END, \
                            CASE WHEN EXISTS(SELECT 1 FROM social_task_origins o WHERE o.task_id=t.id) THEN 1 ELSE 0 END \
                         FROM staff_tasks t WHERE t.id=$1 AND t.company_id=$2",
                    )
                    .bind(source.id.as_str())
                    .bind(company)
                    .bind(author)
                    .bind(now)
                    .fetch_optional(&mut *self.connection)
                    .await?;
                    match row {
                        Some(row) => (
                            row.try_get::<i64, _>(0)?,
                            row.try_get::<i32, _>(1)? == 1,
                            row.try_get::<i32, _>(2)? == 1,
                        ),
                        None => (0, false, false),
                    }
                }
                "pms_record" => {
                    let row = sqlx::query(
                        "SELECT pr.version, \
                            CASE WHEN $5::text IS NULL AND ($6::text IS NULL OR pr.branch_id=$6) \
                              AND EXISTS(SELECT 1 FROM assignments pa \
                                WHERE pa.user_id=$3 AND pa.company_id=pr.company_id AND pa.id=$7 \
                                AND pa.revoked_at IS NULL AND pa.valid_from<=$4 AND pa.valid_until>$4 \
                                AND iam_assignment_active(pa.id,$4) AND iam_principal_active(pa.user_id,pa.company_id,$4) \
                                AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id)) \
                                AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active') \
                                AND iam_role_allows(pa.role,pa.company_id,'pms.read') \
                                AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) \
                                AND ((pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance'))) \
                                  OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier'))) \
                                  OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports'))) \
                                  OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id))) \
                                  OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id))) \
                                  OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id))) \
                                  OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports'))))) \
                            THEN 1 ELSE 0 END \
                         FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at, \
                                p.company_id,p.branch_id,p.name property_name,p.business_date \
                              FROM pms_records r JOIN pms_properties p ON p.id=r.property_id \
                              UNION ALL \
                              SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date \
                              FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id \
                              UNION ALL \
                              SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date \
                              FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr \
                         WHERE pr.id=$1 AND pr.company_id=$2",
                    )
                    .bind(source.id.as_str())
                    .bind(company)
                    .bind(author)
                    .bind(now)
                    .bind(self.scope.department_id.as_deref())
                    .bind(self.scope.branch_id.as_deref())
                    .bind(self.scope.assignment_id.as_str())
                    .fetch_optional(&mut *self.connection)
                    .await?;
                    match row {
                        Some(row) => (
                            row.try_get::<i64, _>(0)?,
                            row.try_get::<i32, _>(1)? == 1,
                            false,
                        ),
                        None => (0, false, false),
                    }
                }
                _ => {
                    return Err(BusinessError::invalid(
                        "SOCIAL_INPUT_INVALID",
                        "Provide a valid collaboration value.",
                    )
                    .into());
                }
            };
            resolved_sources.push(HandoverSourceAuthority {
                kind: source.kind.clone(),
                id: source.id.clone(),
                current_version,
                available,
                private,
            });
        }
        let pms_only = sources.iter().all(|source| source.kind == "pms_record");
        let mut resolved_recipients = Vec::with_capacity(recipient_ids.len());
        for recipient_id in recipient_ids {
            // The retained eligible sets exclude the author in both the
            // people-in-scope roster and the PMS recipient assignments.
            let is_author = recipient_id.as_str() == author;
            let staff = !is_author
                && sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM hr_people p \
                     JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id \
                     WHERE p.company_id=$1 AND p.user_id=$2 AND p.status='active' \
                     AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL \
                     AND e.status='active' \
                     AND e.start_date<=to_char(to_timestamp($3::double precision/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD') \
                     AND (e.end_date IS NULL OR e.end_date>=to_char(to_timestamp($3::double precision/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD')) \
                     AND ($4::text IS NULL OR e.department_id=$4) \
                     AND ($5::text IS NULL OR e.branch_id=$5) \
                     AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=p.user_id AND a.company_id=p.company_id \
                       AND a.revoked_at IS NULL AND a.valid_from<=$3 AND a.valid_until>$3 \
                       AND iam_assignment_active(a.id,$3) AND iam_principal_active(a.user_id,a.company_id,$3)))",
                )
                .bind(company)
                .bind(recipient_id.as_str())
                .bind(now)
                .bind(self.scope.department_id.as_deref())
                .bind(self.scope.branch_id.as_deref())
                .fetch_one(&mut *self.connection)
                .await?;
            let pms = !is_author
                && sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=$1 AND a.user_id=$2 AND a.user_id<>$3 \
                     AND a.revoked_at IS NULL AND a.valid_from<=$4 AND a.valid_until>$4 \
                     AND iam_assignment_active(a.id,$4) AND iam_principal_active(a.user_id,a.company_id,$4) \
                     AND a.scope_kind IN ('holding','branch') \
                     AND ($5::text IS NULL OR a.scope_kind='holding' OR a.scope_node_id=$5) \
                     AND iam_role_allows(a.role,a.company_id,'pms.read'))",
                )
                .bind(company)
                .bind(recipient_id.as_str())
                .bind(author)
                .bind(now)
                .bind(self.scope.branch_id.as_deref())
                .fetch_one(&mut *self.connection)
                .await?;
            let eligible = if pms_only { pms } else { staff || pms };
            let mut access = true;
            for source in &resolved_sources {
                if !source.available || source.private {
                    access = false;
                    break;
                }
                let readable = match source.kind.as_str() {
                    "pms_record" => sqlx::query(
                        "SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at, \
                                p.company_id,p.branch_id,p.name property_name,p.business_date \
                              FROM pms_records r JOIN pms_properties p ON p.id=r.property_id \
                              UNION ALL \
                              SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date \
                              FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id \
                              UNION ALL \
                              SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date \
                              FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr \
                         WHERE pr.id=$1 AND pr.company_id=$2 \
                         AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=$3 AND pa.company_id=pr.company_id \
                           AND pa.revoked_at IS NULL AND pa.valid_from<=$4 AND pa.valid_until>$4 \
                           AND iam_assignment_active(pa.id,$4) AND iam_principal_active(pa.user_id,pa.company_id,$4) \
                           AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id)) \
                           AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active') \
                           AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) \
                           AND ((pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance'))) \
                             OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier'))) \
                             OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports'))) \
                             OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id))) \
                             OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id))) \
                             OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id))) \
                             OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports'))))) \
                         LIMIT 1",
                    )
                    .bind(source.id.as_str())
                    .bind(company)
                    .bind(recipient_id.as_str())
                    .bind(now)
                    .fetch_optional(&mut *self.connection)
                    .await?
                    .is_some(),
                    "staff_task" => sqlx::query(
                        "SELECT 1 FROM staff_tasks t WHERE t.id=$1 AND t.company_id=$2 \
                         AND (iam_same_person(t.creator_user_id,$3,t.company_id) \
                           OR iam_same_person(t.assignee_user_id,$3,t.company_id) \
                           OR EXISTS(SELECT 1 FROM staff_task_delegations d WHERE d.task_id=t.id \
                             AND d.company_id=t.company_id AND d.status='active' \
                             AND d.starts_at<=$4 AND d.expires_at>$4 \
                             AND iam_same_person(d.delegate_user_id,$3,t.company_id)) \
                           OR EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=t.project_id \
                             AND p.company_id=t.company_id AND iam_same_person(p.owner_user_id,$3,t.company_id)) \
                           OR EXISTS(SELECT 1 FROM staff_project_members pm WHERE pm.project_id=t.project_id AND pm.user_id=$3) \
                           OR EXISTS(SELECT 1 FROM erpx_json_each(t.start_approvers_json) WHERE value=$3) \
                           OR EXISTS(SELECT 1 FROM erpx_json_each(t.completion_approvers_json) WHERE value=$3) \
                           OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id \
                             WHERE ai.record_type='task' AND ai.record_id=t.id AND ai.company_id=t.company_id \
                             AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant \
                               WHERE iam_same_person(participant.user_id,$3,ai.company_id)))) \
                         LIMIT 1",
                    )
                    .bind(source.id.as_str())
                    .bind(company)
                    .bind(recipient_id.as_str())
                    .bind(now)
                    .fetch_optional(&mut *self.connection)
                    .await?
                    .is_some(),
                    _ => false,
                };
                if !readable {
                    access = false;
                    break;
                }
            }
            resolved_recipients.push(HandoverRecipientAuthority {
                user_id: recipient_id.clone(),
                eligible,
                access,
            });
        }
        Ok(HandoverAuthority {
            bangkok_date: handover_bangkok_date(now),
            sources: resolved_sources,
            recipients: resolved_recipients,
        })
    }
}

fn decode_receipt(value: &Value) -> Result<Receipt, Error> {
    let status = match value["status"].as_str() {
        Some("published") => "published",
        Some("draft") => "draft",
        Some("cancelled") => "cancelled",
        Some("archived") => "archived",
        Some("reported") => "reported",
        Some("moderated") => "moderated",
        Some("active") => "active",
        Some("inactive") => "inactive",
        Some("followed") => "followed",
        Some("unfollowed") => "unfollowed",
        Some("tombstoned") => "tombstoned",
        _ => {
            return Err(source_changed(
                "COLLABORATION_RECEIPT_INVALID",
                "The stored Social receipt has an unknown status.",
            ));
        }
    };
    let id = value["id"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            source_changed(
                "COLLABORATION_RECEIPT_INVALID",
                "The stored Social receipt has no identifier.",
            )
        })?;
    let version = value["version"]
        .as_i64()
        .filter(|value| *value > 0)
        .ok_or_else(|| {
            source_changed(
                "COLLABORATION_RECEIPT_INVALID",
                "The stored Social receipt has no version.",
            )
        })?;
    Ok(Receipt {
        id: id.into(),
        version,
        status,
    })
}

impl SocialUnit for PgSocialUnit<'_> {
    type Error = Error;

    async fn authorize(&mut self, _access: Access) -> Result<SocialActor, Error> {
        if let Some(actor) = &self.actor {
            return Ok(actor.clone());
        }
        self.verify_authority().await
    }

    async fn replay(&mut self, change: &Change) -> Result<Option<Receipt>, Error> {
        let actor = self.verify_authority().await?;
        let operation = Self::operation(change);
        let record_id = Self::record_id(&self.key, change)?;
        let request = fingerprint(operation, change);
        let value = command_ledger::replay(
            &mut *self.connection,
            self.key.as_str(),
            operation,
            actor.user_id.as_str(),
            &record_id,
            &request,
            actor.company_id.as_str(),
        )
        .await?;
        self.change = Some(change.clone());
        self.request_fingerprint = Some(request);
        self.before_apply = true;
        match value {
            Some(value) => {
                let receipt = decode_receipt(&value)?;
                self.receipt = Some(receipt.clone());
                Ok(Some(receipt))
            }
            None => {
                self.receipt = None;
                Ok(None)
            }
        }
    }

    async fn post(&mut self, id: &str) -> Result<PostSnapshot, Error> {
        self.post(id).await?.ok_or_else(|| post_not_found().into())
    }

    async fn draft(&mut self, id: &str) -> Result<Option<DraftSnapshot>, Error> {
        let row = sqlx::query(
            "SELECT id,author_id,company_id,version,published_post_id,body,branch_id,department_id,audience_kind,audience_id,participants_json,sources_json,purpose,mentions_json,content_json,rich_content_json,cancelled_at,comment_parent_post_id,published_comment_id,edit_post_id,edit_post_version,edit_saved_version FROM social_post_drafts WHERE id=$1",
        )
        .bind(id)
        .fetch_optional(&mut *self.connection)
        .await?;
        row.map(|row| {
            Ok(DraftSnapshot {
                id: row.try_get(0)?,
                author_id: row.try_get(1)?,
                company_id: row.try_get(2)?,
                version: row.try_get(3)?,
                published_post_id: row.try_get(4)?,
                body: row.try_get(5)?,
                branch_id: row.try_get(6)?,
                department_id: row.try_get(7)?,
                audience_kind: row.try_get(8)?,
                audience_id: row.try_get(9)?,
                participants_json: row.try_get(10)?,
                sources_json: row.try_get(11)?,
                purpose: row.try_get(12)?,
                mentions_json: row.try_get(13)?,
                content_json: row.try_get(14)?,
                rich_content_json: row.try_get(15)?,
                cancelled_at: row.try_get(16)?,
                comment_parent_post_id: row.try_get(17)?,
                published_comment_id: row.try_get(18)?,
                edit_post_id: row.try_get(19)?,
                edit_post_version: row.try_get(20)?,
                edit_saved_version: row.try_get(21)?,
            })
        })
        .transpose()
    }
    async fn comment(&mut self, id: &str, post_id: &str) -> Result<CommentSnapshot, Error> {
        read_comment(&mut *self.connection, id, post_id)
            .await?
            .ok_or_else(|| comment_not_found().into())
    }

    async fn resolve_person(&mut self, id: &str) -> Result<Option<String>, Error> {
        Ok(sqlx::query_scalar(
            "SELECT COALESCE(NULLIF(p.preferred_name,''),p.legal_name) FROM hr_people p \
             WHERE p.company_id=$1 AND p.user_id=$2 AND p.status='active' AND p.merged_into_id IS NULL \
             AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=p.company_id AND a.user_id=p.user_id \
               AND a.revoked_at IS NULL AND a.valid_from<=$3 AND a.valid_until>$3 \
               AND iam_assignment_active(a.id,$3) AND iam_principal_active(a.user_id,a.company_id,$3)) LIMIT 1",
        )
        .bind(self.scope.company_id.as_str())
        .bind(id)
        .bind(self.scope.now)
        .fetch_optional(&mut *self.connection)
        .await?)
    }

    async fn resolve_record(&mut self, module: &str, id: &str) -> Result<Option<String>, Error> {
        self.records
            .resolve_record(&mut *self.connection, module, id)
            .await
            .map_err(Into::into)
    }

    async fn handover_authority(
        &mut self,
        date: &str,
        recipient_ids: &[String],
        sources: &[HandoverSource],
    ) -> Result<HandoverAuthority, Error> {
        let authority = self.resolve_handover_authority(recipient_ids, sources).await?;
        // Storing the exact request lets the deferred recheck detect
        // source/recipient drift after the owner rows have been staged.
        self.handover = Some((
            date.to_owned(),
            recipient_ids.to_vec(),
            sources.to_vec(),
            authority.clone(),
        ));
        Ok(authority)
    }

    async fn apply(
        &mut self,
        actor: &SocialActor,
        key: &CommandKey,
        plan: OwnerPlan,
    ) -> Result<Receipt, Error> {
        self.verify_authority().await?;
        if actor.company_id != self.scope.company_id.as_str()
            || actor.user_id != self.scope.user_id.as_str()
        {
            return Err(source_changed(
                "SOCIAL_SOURCE_CHANGED",
                "The Social actor changed inside the retained unit.",
            ));
        }
        if key.as_str() != self.key.as_str() {
            return Err(source_changed(
                "SOCIAL_SOURCE_CHANGED",
                "The Social command key changed inside the retained unit.",
            ));
        }
        let request_fingerprint = self.request_fingerprint.clone().ok_or_else(|| {
            source_changed(
                "SOCIAL_REPLAY_REQUIRED",
                "The Social command must resolve its receipt before applying.",
            )
        })?;
        let receipt = {
            let mut unavailable = UnavailableSocialUploadFiles;
            let uploads: &mut dyn SocialUploadFilesPort = match self.uploads.as_mut() {
                Some(port) => &mut **port,
                None => &mut unavailable,
            };
            apply_plan(
                &mut *self.connection,
                actor,
                key,
                &plan,
                self.scope.now,
                uploads,
            )
            .await?
        };
        let effects = retain_effects(&mut *self.connection, &plan, &receipt).await?;

        let (record_type, purpose, event_type) = match &plan {
            OwnerPlan::CreatePost { .. } => (
                "social_post",
                "Publish workplace update",
                "social.post.published",
            ),
            OwnerPlan::CreateStory { .. } => (
                "social_story",
                "Publish workplace story",
                "social.story.published",
            ),
            OwnerPlan::ArchiveStory { .. } => (
                "social_story",
                "Archive workplace story",
                "social.story.archived",
            ),
            OwnerPlan::CreateComment { .. } => (
                "social_comment",
                "Comment on workplace update",
                "social.comment.published",
            ),
            OwnerPlan::UpdateComment { .. } => (
                "social_comment",
                "Edit workplace comment",
                "social.comment.edited",
            ),
            OwnerPlan::TombstoneComment { .. } => (
                "social_comment",
                "Remove workplace comment",
                "social.comment.removed",
            ),
            OwnerPlan::SetReaction { active, .. } => (
                "social_post",
                if *active {
                    "Appreciate workplace update"
                } else {
                    "Remove appreciation"
                },
                if *active {
                    "social.post.appreciated"
                } else {
                    "social.post.unappreciated"
                },
            ),
            OwnerPlan::SetFollow { target, active, .. } => (
                if *target == FollowTarget::Topic {
                    "social_topic"
                } else {
                    "social_post"
                },
                if *active {
                    "Follow workplace conversation"
                } else {
                    "Unfollow workplace conversation"
                },
                match (*target, *active) {
                    (FollowTarget::Topic, true) => "social.topic.followed",
                    (FollowTarget::Topic, false) => "social.topic.unfollowed",
                    (FollowTarget::Post, true) => "social.post.followed",
                    (FollowTarget::Post, false) => "social.post.unfollowed",
                },
            ),
            OwnerPlan::ReportPost { .. } => (
                "social_post",
                "Report workplace update",
                "social.post.reported",
            ),
            OwnerPlan::SaveDraft { .. } => {
                ("social_post", "Save workplace draft", "social.draft.saved")
            }
            OwnerPlan::PublishDraftPost { .. } => (
                "social_post",
                "Publish workplace update",
                "social.post.published",
            ),
            OwnerPlan::EditPost { .. } => {
                ("social_post", "Edit workplace update", "social.post.edited")
            }
            OwnerPlan::RetractPost { .. } => (
                "social_post",
                "Retract workplace update",
                "social.post.retracted",
            ),
            OwnerPlan::UploadDraftCreate { .. } => {
                ("social_post", "Save workplace draft", "social.draft.saved")
            }
            OwnerPlan::UploadDraftCancel { .. } => (
                "social_post",
                "Cancel workplace draft upload",
                "social.draft.cancelled",
            ),
            OwnerPlan::ModeratePost { .. } => (
                "social_post",
                "Moderate workplace update",
                "social.post.moderated",
            ),
            OwnerPlan::PublishHandoverPost { .. } => (
                "social_post",
                "Publish workplace handover",
                "social.handover.published",
            ),
        };
        let value = serde_json::to_value(&receipt).map_err(|_| {
            source_changed(
                "COLLABORATION_RECEIPT_INVALID",
                "The Social result could not be encoded.",
            )
        })?;
        command_ledger::write_ledger(
            &mut *self.connection,
            command_ledger::LedgerRows {
                key: key.as_str(),
                operation: Self::operation(self.change.as_ref().ok_or_else(|| {
                    source_changed(
                        "SOCIAL_REPLAY_REQUIRED",
                        "The Social command lost its retained change.",
                    )
                })?),
                actor: actor.user_id.as_str(),
                company: actor.company_id.as_str(),
                assignment: self.scope.assignment_id.as_str(),
                record_id: &receipt.id,
                record_version: receipt.version,
                fingerprint: &request_fingerprint,
                result: &value,
                record_type,
                purpose,
                event_type,
                now: self.scope.now,
            },
        )
        .await?;
        self.current = Some(effects);
        self.actor = Some(actor.clone());
        self.receipt = Some(receipt.clone());
        self.before_apply = false;
        Ok(receipt)
    }

    async fn flush_deferred(&mut self) -> Result<(), Error> {
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn require_unit_current(&mut self) -> Result<(), Error> {
        self.actor = None;
        self.verify_authority().await?;
        if let Some((_date, recipients, sources, expected)) = self.handover.clone() {
            // Date is fixed for the command; only the source/recipient facts
            // are re-resolved so late Operations/PMS drift rolls the unit back.
            let current = self.resolve_handover_authority(&recipients, &sources).await?;
            if current != expected {
                return Err(source_changed(
                    "HANDOVER_SOURCE_CHANGED",
                    "Selected handover authority changed inside the command unit.",
                ));
            }
        }
        if let Some(current) = &self.current {
            current.require_current(&mut *self.connection).await?;
        }
        if self.before_apply {
            return Ok(());
        }
        let change = self.change.as_ref().ok_or_else(|| {
            source_changed(
                "SOCIAL_SOURCE_CHANGED",
                "The Social command lost its retained change.",
            )
        })?;
        let operation = Self::operation(change);
        let record_id = Self::record_id(&self.key, change)?;
        let request = self.request_fingerprint.as_deref().ok_or_else(|| {
            source_changed(
                "SOCIAL_SOURCE_CHANGED",
                "The Social command lost its request fingerprint.",
            )
        })?;
        let value = command_ledger::replay(
            &mut *self.connection,
            self.key.as_str(),
            operation,
            self.scope.user_id.as_str(),
            &record_id,
            request,
            self.scope.company_id.as_str(),
        )
        .await?
        .ok_or_else(|| {
            source_changed("SOCIAL_SOURCE_CHANGED", "The Social receipt disappeared.")
        })?;
        if let Some(expected) = &self.receipt
            && decode_receipt(&value)? != *expected {
                return Err(source_changed(
                    "SOCIAL_SOURCE_CHANGED",
                    "The Social receipt changed.",
                ));
            }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_requires_current_identifiers_and_bounds_optional_scope() {
        let scope = SocialScope::new("company", "user", "assignment", "  ", 10)
            .unwrap()
            .branch(Some("branch"))
            .unwrap()
            .department(None)
            .unwrap()
            .share_company(true)
            .moderate(true);
        let actor = scope.actor();
        assert_eq!(actor.display_name, "user");
        assert_eq!(actor.branch_id.as_deref(), Some("branch"));
        assert_eq!(actor.department_id, None);
        assert!(actor.can_share_company && actor.can_moderate);
        assert!(SocialScope::new("", "user", "assignment", "User", 10).is_err());
    }

    #[test]
    fn stories_actors_carry_the_scope_read_stories_branches_on() {
        // `read_stories` selects its department predicate from
        // `actor.department_id` and its branch predicate from
        // `actor.branch_id`, both scoped to `actor.company_id`.
        let department = SocialScope::new("company", "user", "assignment", "User", 10)
            .unwrap()
            .branch(Some("branch"))
            .unwrap()
            .department(Some("department"))
            .unwrap()
            .actor();
        assert_eq!(department.company_id, "company");
        assert_eq!(department.branch_id.as_deref(), Some("branch"));
        assert_eq!(department.department_id.as_deref(), Some("department"));

        let branch = SocialScope::new("company", "user", "assignment", "User", 10)
            .unwrap()
            .branch(Some("branch"))
            .unwrap()
            .actor();
        assert_eq!(branch.branch_id.as_deref(), Some("branch"));
        assert_eq!(branch.department_id, None);

        let holding = SocialScope::new("company", "user", "assignment", "User", 10)
            .unwrap()
            .actor();
        assert_eq!(holding.branch_id, None);
        assert_eq!(holding.department_id, None);
    }

    #[test]
    fn replay_record_ids_follow_the_command_key_for_new_rows() {
        let key = CommandKey::new("social-key-0001").unwrap();
        assert_eq!(
            PgSocialUnit::record_id(
                &key,
                &Change::PublishPost {
                    body: "Body".into(),
                    audience: crate::domain::social::Audience::Holding,
                    tags: vec![],
                    mentions: vec![],
                    linked_record: None,
                }
            )
            .unwrap(),
            "post-social-key-0001"
        );
        assert_eq!(
            PgSocialUnit::record_id(
                &key,
                &Change::TombstoneComment {
                    post_id: "post-1".into(),
                    id: "comment-1".into(),
                    expected_version: 1,
                }
            )
            .unwrap(),
            "comment-1"
        );
        assert_eq!(
            PgSocialUnit::record_id(
                &key,
                &Change::SetFollow {
                    target: crate::domain::social::FollowTarget::Topic,
                    target_id: "Policy".into(),
                    active: true,
                }
            )
            .unwrap(),
            "policy"
        );
    }
}
