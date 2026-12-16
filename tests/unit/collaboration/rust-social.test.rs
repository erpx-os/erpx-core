//! Native Social command sequencing with a caller-owned unit. PostgreSQL
//! persistence, Company isolation and readback live in the integration target.
use erpx_collaboration_server::public::social::{
    Access, Audience, Change, CommentSnapshot, CommentState, DraftSnapshot, FollowTarget,
    HandoverAuthority, HandoverRecipientAuthority, HandoverSource, HandoverSourceAuthority,
    MentionInput, MentionKind, OwnerPlan, PostSnapshot, PostState, Receipt, SocialActor,
    SocialUnit, execute, hashtags, normalize_tag, normalize_tags, post_not_found, post_tags, text,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;

struct Unit {
    actor: SocialActor,
    replay: Option<Receipt>,
    posts: BTreeMap<String, PostSnapshot>,
    comments: BTreeMap<String, CommentSnapshot>,
    drafts: BTreeMap<String, DraftSnapshot>,
    people: BTreeMap<String, String>,
    records: BTreeMap<String, String>,
    applied: Option<OwnerPlan>,
    drift: bool,
    handover_date: String,
    handover_version: i64,
    handover_access: bool,
    handover_drift: bool,
    handover_calls: usize,
    handover: Option<(String, Vec<String>, Vec<HandoverSource>, HandoverAuthority)>,
}
impl Unit {
    fn new() -> Self {
        let actor = SocialActor {
            user_id: "user".into(),
            display_name: "User".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            can_share_company: true,
            can_moderate: false,
            can_hide_posts: false,
        };
        let post = PostSnapshot {
            id: "post-1".into(),
            author_id: "user".into(),
            author_name: "User".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            audience: Audience::Branch,
            body: "Body".into(),
            version: 2,
            state: PostState::Published,
            topics: vec![],
            mentions: vec![],
            linked_record: None,
            content_json: None,
            rich_content_json: None,
            created_at: 1,
        };
        let comment = CommentSnapshot {
            id: "comment-1".into(),
            post_id: "post-1".into(),
            author_id: "user".into(),
            state: CommentState::Published,
            version: 2,
            body: "Body".into(),
            created_at: 1,
        };
        Self {
            actor,
            replay: None,
            posts: BTreeMap::from([("post-1".into(), post)]),
            comments: BTreeMap::from([("comment-1".into(), comment)]),
            drafts: BTreeMap::new(),
            people: BTreeMap::from([("person-1".into(), "Person One".into())]),
            records: BTreeMap::from([(
                "people_payroll/leave-1".into(),
                "LR-1 · Leave request".into(),
            )]),
            applied: None,
            drift: false,
            handover_date: "2026-11-24".into(),
            handover_version: 3,
            handover_access: true,
            handover_drift: false,
            handover_calls: 0,
            handover: None,
        }
    }
}
impl SocialUnit for Unit {
    type Error = BusinessError;
    async fn authorize(&mut self, _: Access) -> Result<SocialActor, BusinessError> {
        Ok(self.actor.clone())
    }
    async fn replay(&mut self, _: &Change) -> Result<Option<Receipt>, BusinessError> {
        Ok(self.replay.clone())
    }
    async fn post(&mut self, id: &str) -> Result<PostSnapshot, BusinessError> {
        self.posts.get(id).cloned().ok_or_else(post_not_found)
    }
    async fn draft(&mut self, id: &str) -> Result<Option<DraftSnapshot>, BusinessError> {
        Ok(self.drafts.get(id).cloned())
    }
    async fn comment(&mut self, id: &str, post_id: &str) -> Result<CommentSnapshot, BusinessError> {
        self.comments
            .get(id)
            .filter(|comment| comment.post_id == post_id)
            .cloned()
            .ok_or_else(|| {
                BusinessError::new(FailureKind::NotFound, "COMMENT_NOT_FOUND", "missing")
            })
    }
    async fn resolve_person(&mut self, id: &str) -> Result<Option<String>, BusinessError> {
        Ok(self.people.get(id).cloned())
    }
    async fn resolve_record(
        &mut self,
        module: &str,
        id: &str,
    ) -> Result<Option<String>, BusinessError> {
        Ok(self.records.get(&format!("{module}/{id}")).cloned())
    }
    async fn handover_authority(
        &mut self,
        date: &str,
        recipient_ids: &[String],
        sources: &[HandoverSource],
    ) -> Result<HandoverAuthority, BusinessError> {
        self.handover_calls += 1;
        let drifted = self.handover_drift && self.handover_calls > 1;
        let authority = HandoverAuthority {
            bangkok_date: self.handover_date.clone(),
            sources: sources
                .iter()
                .map(|source| HandoverSourceAuthority {
                    kind: source.kind.clone(),
                    id: source.id.clone(),
                    current_version: self.handover_version + i64::from(drifted),
                    available: true,
                    private: false,
                })
                .collect(),
            recipients: recipient_ids
                .iter()
                .map(|id| HandoverRecipientAuthority {
                    user_id: id.clone(),
                    eligible: true,
                    access: self.handover_access,
                })
                .collect(),
        };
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
        _: &SocialActor,
        key: &CommandKey,
        plan: OwnerPlan,
    ) -> Result<Receipt, BusinessError> {
        let receipt = erpx_collaboration_server::public::social::plan_receipt(key, &plan)?;
        self.applied = Some(plan);
        Ok(receipt)
    }
    async fn flush_deferred(&mut self) -> Result<(), BusinessError> {
        Ok(())
    }
    async fn require_unit_current(&mut self) -> Result<(), BusinessError> {
        if let Some((date, recipients, sources, expected)) = self.handover.clone() {
            let current = self
                .handover_authority(&date, &recipients, &sources)
                .await?;
            if current != expected {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "SOCIAL_SOURCE_CHANGED",
                    "Handover authority changed",
                ));
            }
        }
        if self.drift {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "SOCIAL_SOURCE_CHANGED",
                "changed",
            ));
        }
        Ok(())
    }
}

fn key() -> CommandKey {
    CommandKey::new("social-command-0001").unwrap()
}

fn draft_snapshot(id: &str) -> DraftSnapshot {
    DraftSnapshot {
        id: id.into(),
        author_id: "user".into(),
        company_id: "company".into(),
        version: 1,
        published_post_id: None,
        body: "Draft body".into(),
        branch_id: Some("branch".into()),
        department_id: None,
        audience_kind: Some("branch".into()),
        audience_id: Some("branch".into()),
        participants_json: "[]".into(),
        sources_json: "[]".into(),
        purpose: "update".into(),
        mentions_json: "[]".into(),
        content_json: None,
        rich_content_json: None,
        cancelled_at: None,
        comment_parent_post_id: None,
        published_comment_id: None,
        edit_post_id: None,
        edit_post_version: None,
        edit_saved_version: None,
    }
}

#[test]
fn public_port_exposes_bounded_topic_and_audience_values() {
    assert_eq!(
        post_tags(&["Policy".into()], "Hello #Ops").unwrap(),
        vec!["policy".to_owned(), "ops".to_owned()]
    );
    assert_eq!(normalize_tag(" Ops ").unwrap(), "ops");
    assert_eq!(
        normalize_tag("bad tag").unwrap_err().code,
        "SOCIAL_INPUT_INVALID"
    );
    assert_eq!(
        normalize_tags(&hashtags("  Reply #Ops  ")).unwrap(),
        vec!["ops".to_owned()]
    );
    assert_eq!(text("  Hello  ", 1, 10).unwrap(), "Hello");
    assert_eq!(Audience::parse("branch").unwrap(), Audience::Branch);
    assert_eq!(FollowTarget::parse("topic").unwrap(), FollowTarget::Topic);
    assert_eq!(MentionKind::parse("person").unwrap(), MentionKind::Person);
    assert_eq!(PostState::parse("published").unwrap(), PostState::Published);
    assert_eq!(
        CommentState::parse("tombstoned").unwrap(),
        CommentState::Tombstoned
    );
}

#[tokio::test]
async fn publishes_a_post_with_normalized_topics_resolved_mentions_and_record() {
    let mut unit = Unit::new();
    let receipt = execute(
        &mut unit,
        &key(),
        Change::PublishPost {
            body: "  Hello #Policy  ".into(),
            audience: Audience::Holding,
            tags: vec!["Policy".into(), "ops".into()],
            mentions: vec![
                MentionInput {
                    kind: MentionKind::Person,
                    target_id: "person-1".into(),
                },
                MentionInput {
                    kind: MentionKind::Record,
                    target_id: "people_payroll/leave-1".into(),
                },
            ],
            linked_record: Some(
                erpx_collaboration_server::public::social::LinkedRecordInput {
                    module: "people_payroll".into(),
                    id: "leave-1".into(),
                },
            ),
        },
    )
    .await
    .unwrap();
    assert_eq!((receipt.version, receipt.status), (1, "published"));
    match unit.applied.unwrap() {
        OwnerPlan::CreatePost {
            branch_id,
            body,
            tags,
            mentions,
            linked_record,
            ..
        } => {
            assert_eq!(branch_id, None);
            assert_eq!(body, "Hello #Policy");
            assert_eq!(tags, vec!["policy".to_owned(), "ops".to_owned()]);
            assert_eq!(mentions[0].label, "Person One");
            assert_eq!(mentions[1].label, "LR-1 · Leave request");
            assert_eq!(linked_record.unwrap().label, "LR-1 · Leave request");
        }
        other => panic!("unexpected plan {other:?}"),
    }
}

#[tokio::test]
async fn creates_and_archives_a_story_with_owner_versions() {
    let mut unit = Unit::new();
    let created = execute(
        &mut unit,
        &key(),
        Change::CreateStory {
            title: "  News  ".into(),
            body: " Current story ".into(),
            theme: "sage".into(),
            audience: Audience::Holding,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (created.id.as_str(), created.version, created.status),
        ("story-social-command-0001", 1, "published")
    );
    match unit.applied.take().unwrap() {
        OwnerPlan::CreateStory {
            title,
            body,
            theme,
            branch_id,
            ..
        } => {
            assert_eq!(title, "News");
            assert_eq!(body, "Current story");
            assert_eq!(theme, "sage");
            assert_eq!(branch_id, None);
        }
        other => panic!("unexpected plan {other:?}"),
    }
    let archived = execute(
        &mut unit,
        &CommandKey::new("social-command-0002").unwrap(),
        Change::ArchiveStory {
            id: "story-1".into(),
            expected_version: 1,
        },
    )
    .await
    .unwrap();
    assert_eq!((archived.version, archived.status), (2, "archived"));
    match unit.applied.unwrap() {
        OwnerPlan::ArchiveStory {
            id,
            expected_version,
        } => {
            assert_eq!((id.as_str(), expected_version), ("story-1", 1));
        }
        other => panic!("unexpected plan {other:?}"),
    }
}

#[tokio::test]
async fn denies_company_audience_without_current_scope_before_writing() {
    let mut unit = Unit::new();
    unit.actor.can_share_company = false;
    let error = execute(
        &mut unit,
        &key(),
        Change::PublishPost {
            body: "Hello".into(),
            audience: Audience::Holding,
            tags: vec![],
            mentions: vec![],
            linked_record: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "AUDIENCE_FORBIDDEN");
    assert!(unit.applied.is_none());
}

#[tokio::test]
async fn comment_publish_edit_and_moderation_keep_cas_and_authority() {
    let mut unit = Unit::new();
    let publish = execute(
        &mut unit,
        &key(),
        Change::PublishComment {
            post_id: "post-1".into(),
            body: "  Reply #Ops  ".into(),
            parent_comment_id: None,
            comment_upload_id: None,
            mentions: vec![],
        },
    )
    .await
    .unwrap();
    assert_eq!((publish.version, publish.status), (1, "published"));
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::CreateComment { tags, .. } => {
            assert_eq!(tags, &vec!["ops".to_owned()]);
        }
        other => panic!("unexpected plan {other:?}"),
    }
    let edit = execute(
        &mut unit,
        &CommandKey::new("social-command-0002").unwrap(),
        Change::EditComment {
            post_id: "post-1".into(),
            id: "comment-1".into(),
            expected_version: 2,
            body: "Edited".into(),
            mentions: vec![],
        },
    )
    .await
    .unwrap();
    assert_eq!((edit.version, edit.status), (3, "published"));
    let stale = execute(
        &mut unit,
        &CommandKey::new("social-command-0003").unwrap(),
        Change::EditComment {
            post_id: "post-1".into(),
            id: "comment-1".into(),
            expected_version: 1,
            body: "Stale".into(),
            mentions: vec![],
        },
    )
    .await
    .unwrap_err();
    assert_eq!(stale.code, "VERSION_CONFLICT");
    unit.comments.get_mut("comment-1").unwrap().author_id = "other".into();
    let denied = execute(
        &mut unit,
        &CommandKey::new("social-command-0004").unwrap(),
        Change::TombstoneComment {
            post_id: "post-1".into(),
            id: "comment-1".into(),
            expected_version: 2,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(denied.code, "COMMENT_AUTHOR_REQUIRED");
    unit.actor.can_moderate = true;
    let moderated = execute(
        &mut unit,
        &CommandKey::new("social-command-0005").unwrap(),
        Change::TombstoneComment {
            post_id: "post-1".into(),
            id: "comment-1".into(),
            expected_version: 2,
        },
    )
    .await
    .unwrap();
    assert_eq!(moderated.status, "tombstoned");
}

#[tokio::test]
async fn reaction_and_follow_are_idempotent_flags_not_audience_grants() {
    let mut unit = Unit::new();
    let reaction = execute(
        &mut unit,
        &key(),
        Change::SetReaction {
            post_id: "post-1".into(),
            active: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(reaction.version, 2);
    assert_eq!(reaction.status, "active");
    assert!(matches!(
        unit.applied,
        Some(OwnerPlan::SetReaction { active: true, .. })
    ));
    let follow = execute(
        &mut unit,
        &CommandKey::new("social-command-0002").unwrap(),
        Change::SetFollow {
            target: FollowTarget::Topic,
            target_id: "Policy".into(),
            active: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(follow.status, "followed");
    assert!(matches!(
        unit.applied,
        Some(OwnerPlan::SetFollow {
            target_id,
            active: true,
            ..
        }) if target_id == "policy"
    ));
}

#[tokio::test]
async fn report_requires_a_published_readable_post_and_bounded_reason() {
    let mut unit = Unit::new();
    let receipt = execute(
        &mut unit,
        &key(),
        Change::ReportPost {
            post_id: "post-1".into(),
            reason: " Spam ".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (receipt.id.as_str(), receipt.status),
        ("post-1", "reported")
    );
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::ReportPost {
            id,
            post_id,
            reporter_id,
            reason,
        } => {
            assert_eq!(id, "report-social-command-0001");
            assert_eq!(post_id, "post-1");
            assert_eq!(reporter_id, "user");
            assert_eq!(reason, "Spam");
        }
        other => panic!("unexpected plan {other:?}"),
    }
    let missing = execute(
        &mut unit,
        &CommandKey::new("social-command-0002").unwrap(),
        Change::ReportPost {
            post_id: "post-x".into(),
            reason: "Spam".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(missing.code, "POST_NOT_FOUND");
    let empty = execute(
        &mut unit,
        &CommandKey::new("social-command-0003").unwrap(),
        Change::ReportPost {
            post_id: "post-1".into(),
            reason: "   ".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(empty.code, "SOCIAL_INPUT_INVALID");
}

#[tokio::test]
async fn saves_and_updates_a_draft_with_version_replay_and_author_scope() {
    let mut unit = Unit::new();
    let created = execute(
        &mut unit,
        &key(),
        Change::SavePostDraft {
            id: None,
            body: " Draft ".into(),
            audience_kind: Some("branch".into()),
            audience_id: Some("branch".into()),
            participants: vec![],
            sources_json: "[]".into(),
            purpose: "update".into(),
            mentions: vec![],
            content_json: None,
            rich_content_json: None,
            expected_version: 1,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (created.id.as_str(), created.version, created.status),
        ("post-draft-social-command-0001", 1, "draft")
    );
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::SaveDraft { body, version, .. } => {
            assert_eq!(body, "Draft");
            assert_eq!(*version, 1);
        }
        other => panic!("unexpected plan {other:?}"),
    }
    unit.drafts
        .insert(created.id.clone(), draft_snapshot(&created.id));
    let updated = execute(
        &mut unit,
        &CommandKey::new("social-command-0002").unwrap(),
        Change::SavePostDraft {
            id: Some(created.id.clone()),
            body: "Updated".into(),
            audience_kind: Some("branch".into()),
            audience_id: Some("branch".into()),
            participants: vec![],
            sources_json: "[]".into(),
            purpose: "update".into(),
            mentions: vec![],
            content_json: None,
            rich_content_json: None,
            expected_version: 1,
        },
    )
    .await
    .unwrap();
    assert_eq!(updated.version, 2);
    unit.drafts.get_mut(&created.id).unwrap().version = 2;
    let stale = execute(
        &mut unit,
        &CommandKey::new("social-command-0003").unwrap(),
        Change::SavePostDraft {
            id: Some(created.id.clone()),
            body: "Stale".into(),
            audience_kind: None,
            audience_id: None,
            participants: vec![],
            sources_json: "[]".into(),
            purpose: "update".into(),
            mentions: vec![],
            content_json: None,
            rich_content_json: None,
            expected_version: 1,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(stale.code, "VERSION_CONFLICT");
    unit.drafts.get_mut(&created.id).unwrap().published_post_id = Some("post".into());
    let gone = execute(
        &mut unit,
        &CommandKey::new("social-command-0004").unwrap(),
        Change::SavePostDraft {
            id: Some(created.id.clone()),
            body: "Gone".into(),
            audience_kind: None,
            audience_id: None,
            participants: vec![],
            sources_json: "[]".into(),
            purpose: "update".into(),
            mentions: vec![],
            content_json: None,
            rich_content_json: None,
            expected_version: 2,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(gone.code, "DRAFT_NOT_FOUND");
}

#[tokio::test]
async fn publishes_a_draft_by_binding_the_retained_author_version() {
    let mut unit = Unit::new();
    let id = "post-draft-social-command-0001";
    unit.drafts.insert(id.into(), draft_snapshot(id));
    let receipt = execute(
        &mut unit,
        &key(),
        Change::PublishDraft {
            id: id.into(),
            version: 1,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (receipt.id.as_str(), receipt.version, receipt.status),
        ("post-post-draft-social-command-0001", 1, "published")
    );
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::PublishDraftPost {
            draft_id,
            draft_version,
            post_id,
            body,
            audience_kind,
            purpose,
            ..
        } => {
            assert_eq!(draft_id, id);
            assert_eq!(*draft_version, 1);
            assert_eq!(post_id, "post-post-draft-social-command-0001");
            assert_eq!(body, "Draft body");
            assert_eq!(audience_kind, "branch");
            assert_eq!(purpose, "update");
        }
        other => panic!("unexpected plan {other:?}"),
    }
    let stale = execute(
        &mut unit,
        &CommandKey::new("social-command-0002").unwrap(),
        Change::PublishDraft {
            id: id.into(),
            version: 2,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(stale.code, "VERSION_CONFLICT");
    unit.drafts.get_mut(id).unwrap().published_post_id = Some("post-existing".into());
    let gone = execute(
        &mut unit,
        &CommandKey::new("social-command-0003").unwrap(),
        Change::PublishDraft {
            id: id.into(),
            version: 1,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(gone.code, "DRAFT_NOT_FOUND");
}

fn save_draft(body: &str) -> Change {
    Change::SavePostDraft {
        id: None,
        body: body.into(),
        audience_kind: Some("branch".into()),
        audience_id: Some("branch".into()),
        participants: vec![],
        sources_json: "[]".into(),
        purpose: "update".into(),
        mentions: vec![],
        content_json: None,
        rich_content_json: None,
        expected_version: 1,
    }
}

fn rich_doc(text: &str) -> String {
    serde_json::json!({"version":1,"blocks":[{"type":"text","doc":{"type":"doc","content":[{"type":"text","text":text}]}}]})
        .to_string()
}

#[tokio::test]
async fn draft_save_rejects_changed_content_duplicate_sources_and_rich_drift_before_apply() {
    let mut unit = Unit::new();
    // Content/body mismatch.
    let mut change = save_draft("Changed");
    if let Change::SavePostDraft { content_json, .. } = &mut change {
        *content_json = Some(r#"[{"type":"text","text":"Original"}]"#.into());
    }
    let err = execute(&mut unit, &key(), change).await.unwrap_err();
    assert_eq!(err.code, "POST_CONTENT_CHANGED");
    assert!(unit.applied.is_none());
    // Duplicate linked sources.
    let mut change = save_draft("Text");
    if let Change::SavePostDraft { sources_json, .. } = &mut change {
        *sources_json =
            r#"[{"kind":"staff_task","id":"task-1"},{"kind":"staff_task","id":"task-1"}]"#.into();
    }
    let err = execute(
        &mut unit,
        &CommandKey::new("social-command-0010").unwrap(),
        change,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, "SOURCE_DUPLICATE");
    assert!(unit.applied.is_none());
    // Unknown source kind.
    let mut change = save_draft("Text");
    if let Change::SavePostDraft { sources_json, .. } = &mut change {
        *sources_json = r#"[{"kind":"project","id":"x"}]"#.into();
    }
    let err = execute(
        &mut unit,
        &CommandKey::new("social-command-0011").unwrap(),
        change,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, "SOCIAL_INPUT_INVALID");
    assert!(unit.applied.is_none());
    // Rich document body drift.
    let mut change = save_draft("Hello");
    if let Change::SavePostDraft {
        rich_content_json, ..
    } = &mut change
    {
        *rich_content_json = Some(rich_doc("Other"));
    }
    let err = execute(
        &mut unit,
        &CommandKey::new("social-command-0012").unwrap(),
        change,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, "RICH_CONTENT_INVALID");
    assert!(unit.applied.is_none());
    // Matching rich content saves.
    let mut change = save_draft("Hello");
    if let Change::SavePostDraft {
        rich_content_json, ..
    } = &mut change
    {
        *rich_content_json = Some(rich_doc("Hello"));
    }
    execute(
        &mut unit,
        &CommandKey::new("social-command-0013").unwrap(),
        change,
    )
    .await
    .unwrap();
    assert!(matches!(unit.applied, Some(OwnerPlan::SaveDraft { .. })));
}

#[tokio::test]
async fn draft_update_requires_rich_reload_and_publish_revalidates_mentions_and_images() {
    let mut unit = Unit::new();
    let id = "post-draft-rich-1";
    let mut draft = draft_snapshot(id);
    draft.rich_content_json = Some(rich_doc("Draft body"));
    unit.drafts.insert(id.into(), draft);
    // Update without rich content against a rich draft.
    let mut change = save_draft("Draft body");
    if let Change::SavePostDraft {
        id: draft_id,
        expected_version,
        ..
    } = &mut change
    {
        *draft_id = Some(id.into());
        *expected_version = 1;
    }
    let err = execute(&mut unit, &key(), change).await.unwrap_err();
    assert_eq!(err.code, "RICH_CONTENT_REQUIRED");
    assert!(unit.applied.is_none());
    // Publish re-resolves a stale mention label.
    let mut draft = draft_snapshot(id);
    draft.mentions_json = r#"[{"kind":"person","targetId":"person-1","label":"Stale"}]"#.into();
    unit.drafts.insert(id.into(), draft);
    execute(
        &mut unit,
        &CommandKey::new("social-command-0020").unwrap(),
        Change::PublishDraft {
            id: id.into(),
            version: 1,
        },
    )
    .await
    .unwrap();
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::PublishDraftPost { mentions, .. } => {
            assert_eq!(mentions.len(), 1);
            assert_eq!(mentions[0].label, "Person One");
        }
        other => panic!("unexpected plan {other:?}"),
    }
    // Vanished mention target blocks publication before apply.
    unit.applied = None;
    unit.people.remove("person-1");
    let err = execute(
        &mut unit,
        &CommandKey::new("social-command-0021").unwrap(),
        Change::PublishDraft {
            id: id.into(),
            version: 1,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, "MENTION_TARGET_NOT_FOUND");
    assert!(unit.applied.is_none());
    // Pending content image blocks publication.
    unit.people.insert("person-1".into(), "Person One".into());
    let mut draft = draft_snapshot(id);
    draft.content_json = Some(
        r#"[{"type":"text","text":"Draft body"},{"type":"image","slotId":"slot-1","attachmentId":null,"name":"pending.png"}]"#
            .into(),
    );
    unit.drafts.insert(id.into(), draft);
    let err = execute(
        &mut unit,
        &CommandKey::new("social-command-0022").unwrap(),
        Change::PublishDraft {
            id: id.into(),
            version: 1,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, "POST_IMAGE_PENDING");
    assert!(unit.applied.is_none());
}

#[tokio::test]
async fn post_edit_requires_rich_reload_when_the_post_retains_a_rich_document() {
    let mut unit = Unit::new();
    unit.posts.get_mut("post-1").unwrap().rich_content_json = Some(rich_doc("Body"));
    let err = execute(
        &mut unit,
        &key(),
        Change::EditPost {
            id: "post-1".into(),
            expected_version: 2,
            body: "New body".into(),
            mentions: vec![],
            content_json: None,
            rich_content_json: None,
            edit_upload_id: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, "RICH_CONTENT_REQUIRED");
    assert!(unit.applied.is_none());
    // Content mismatch on edit keeps the edit-specific image code path.
    unit.posts.get_mut("post-1").unwrap().rich_content_json = None;
    let err = execute(
        &mut unit,
        &CommandKey::new("social-command-0030").unwrap(),
        Change::EditPost {
            id: "post-1".into(),
            expected_version: 2,
            body: "New body".into(),
            mentions: vec![],
            content_json: Some(r#"[{"type":"text","text":"Different"}]"#.into()),
            rich_content_json: None,
            edit_upload_id: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, "POST_CONTENT_CHANGED");
    assert!(unit.applied.is_none());
}

#[tokio::test]
async fn upload_drafts_bind_the_retained_comment_and_post_edit_target() {
    let mut unit = Unit::new();
    let mut comment = draft_snapshot("comment-upload-1");
    comment.comment_parent_post_id = Some("post-1".into());
    unit.drafts.insert(comment.id.clone(), comment);
    let receipt = execute(
        &mut unit,
        &key(),
        Change::PublishComment {
            post_id: "post-1".into(),
            body: "Reply".into(),
            parent_comment_id: None,
            mentions: vec![],
            comment_upload_id: Some("comment-upload-1".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!((receipt.version, receipt.status), (1, "published"));
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::CreateComment {
            comment_upload_id, ..
        } => assert_eq!(comment_upload_id.as_deref(), Some("comment-upload-1")),
        other => panic!("unexpected plan {other:?}"),
    }
    let mut foreign = draft_snapshot("comment-upload-2");
    foreign.comment_parent_post_id = Some("post-1".into());
    foreign.author_id = "other".into();
    unit.drafts.insert(foreign.id.clone(), foreign);
    let denied = execute(
        &mut unit,
        &CommandKey::new("social-command-0002").unwrap(),
        Change::PublishComment {
            post_id: "post-1".into(),
            body: "Reply".into(),
            parent_comment_id: None,
            mentions: vec![],
            comment_upload_id: Some("comment-upload-2".into()),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(denied.code, "DRAFT_NOT_FOUND");

    let mut edit = draft_snapshot("post-edit-upload-1");
    edit.edit_post_id = Some("post-1".into());
    edit.edit_post_version = Some(2);
    unit.drafts.insert(edit.id.clone(), edit);
    let edited = execute(
        &mut unit,
        &CommandKey::new("social-command-0003").unwrap(),
        Change::EditPost {
            id: "post-1".into(),
            expected_version: 2,
            body: "Edited".into(),
            mentions: vec![],
            content_json: None,
            rich_content_json: None,
            edit_upload_id: Some("post-edit-upload-1".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!((edited.version, edited.status), (3, "published"));
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::EditPost { edit_upload_id, .. } => {
            assert_eq!(edit_upload_id.as_deref(), Some("post-edit-upload-1"))
        }
        other => panic!("unexpected plan {other:?}"),
    }
    let stale = execute(
        &mut unit,
        &CommandKey::new("social-command-0004").unwrap(),
        Change::EditPost {
            id: "post-1".into(),
            expected_version: 1,
            body: "Stale".into(),
            mentions: vec![],
            content_json: None,
            rich_content_json: None,
            edit_upload_id: Some("post-edit-upload-1".into()),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(stale.code, "VERSION_CONFLICT");
    unit.drafts
        .get_mut("post-edit-upload-1")
        .unwrap()
        .edit_post_version = Some(1);
    let unavailable = execute(
        &mut unit,
        &CommandKey::new("social-command-0005").unwrap(),
        Change::EditPost {
            id: "post-1".into(),
            expected_version: 2,
            body: "Edited".into(),
            mentions: vec![],
            content_json: None,
            rich_content_json: None,
            edit_upload_id: Some("post-edit-upload-1".into()),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(unavailable.code, "DRAFT_NOT_FOUND");
}

#[tokio::test]
async fn edits_and_retracts_only_the_authors_current_post_with_a_revision_plan() {
    let mut unit = Unit::new();
    let edited = execute(
        &mut unit,
        &key(),
        Change::EditPost {
            id: "post-1".into(),
            expected_version: 2,
            body: " Edited ".into(),
            mentions: vec![],
            content_json: None,
            rich_content_json: None,
            edit_upload_id: None,
        },
    )
    .await
    .unwrap();
    assert_eq!((edited.version, edited.status), (3, "published"));
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::EditPost {
            body,
            expected_version,
            mentions_json,
            ..
        } => {
            assert_eq!(body, "Edited");
            assert_eq!(*expected_version, 2);
            assert_eq!(mentions_json, "[]");
        }
        other => panic!("unexpected plan {other:?}"),
    }
    let stale = execute(
        &mut unit,
        &CommandKey::new("social-command-0002").unwrap(),
        Change::EditPost {
            id: "post-1".into(),
            expected_version: 1,
            body: "Stale".into(),
            mentions: vec![],
            content_json: None,
            rich_content_json: None,
            edit_upload_id: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(stale.code, "VERSION_CONFLICT");
    unit.posts.get_mut("post-1").unwrap().author_id = "other".into();
    let denied = execute(
        &mut unit,
        &CommandKey::new("social-command-0003").unwrap(),
        Change::RetractPost {
            id: "post-1".into(),
            expected_version: 2,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(denied.code, "POST_AUTHOR_REQUIRED");
    unit.posts.get_mut("post-1").unwrap().author_id = "user".into();
    let retracted = execute(
        &mut unit,
        &CommandKey::new("social-command-0004").unwrap(),
        Change::RetractPost {
            id: "post-1".into(),
            expected_version: 2,
        },
    )
    .await
    .unwrap();
    assert_eq!((retracted.version, retracted.status), (3, "archived"));
}

#[tokio::test]
async fn creates_and_cancels_comment_and_post_edit_upload_drafts() {
    let mut unit = Unit::new();
    let comment = execute(
        &mut unit,
        &key(),
        Change::CommentUploadCreate {
            post_id: "post-1".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (comment.id.as_str(), comment.version, comment.status),
        ("comment-upload-social-command-0001", 1, "draft")
    );
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::UploadDraftCreate {
            comment_parent_post_id,
            edit_post_id,
            ..
        } => {
            assert_eq!(comment_parent_post_id.as_deref(), Some("post-1"));
            assert!(edit_post_id.is_none());
        }
        other => panic!("unexpected plan {other:?}"),
    }
    let mut snapshot = draft_snapshot("comment-upload-social-command-0001");
    snapshot.comment_parent_post_id = Some("post-1".into());
    unit.drafts.insert(snapshot.id.clone(), snapshot);
    let cancelled = execute(
        &mut unit,
        &CommandKey::new("social-command-0002").unwrap(),
        Change::CommentUploadCancel {
            id: "comment-upload-social-command-0001".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!((cancelled.version, cancelled.status), (2, "cancelled"));
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::UploadDraftCancel { id, version } => {
            assert_eq!(id, "comment-upload-social-command-0001");
            assert_eq!(*version, 2);
        }
        other => panic!("unexpected plan {other:?}"),
    }
    let edit = execute(
        &mut unit,
        &CommandKey::new("social-command-0003").unwrap(),
        Change::PostEditUploadCreate {
            post_id: "post-1".into(),
            expected_version: 2,
        },
    )
    .await
    .unwrap();
    assert_eq!(edit.id, "post-edit-upload-social-command-0003");
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::UploadDraftCreate {
            edit_post_id,
            edit_post_version,
            ..
        } => {
            assert_eq!(edit_post_id.as_deref(), Some("post-1"));
            assert_eq!(*edit_post_version, Some(2));
        }
        other => panic!("unexpected plan {other:?}"),
    }
    let mut edit_snapshot = draft_snapshot("post-edit-upload-social-command-0003");
    edit_snapshot.edit_post_id = Some("post-1".into());
    edit_snapshot.edit_post_version = Some(2);
    unit.drafts.insert(edit_snapshot.id.clone(), edit_snapshot);
    let edit_cancelled = execute(
        &mut unit,
        &CommandKey::new("social-command-0004").unwrap(),
        Change::PostEditUploadCancel {
            id: "post-edit-upload-social-command-0003".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (edit_cancelled.version, edit_cancelled.status),
        (2, "cancelled")
    );
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::UploadDraftCancel { id, version } => {
            assert_eq!(id, "post-edit-upload-social-command-0003");
            assert_eq!(*version, 2);
        }
        other => panic!("unexpected plan {other:?}"),
    }
}

#[tokio::test]
async fn only_a_company_moderator_may_hide_a_post() {
    let mut unit = Unit::new();
    let denied = execute(
        &mut unit,
        &key(),
        Change::ModeratePost {
            id: "post-1".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(denied.code, "POST_MODERATOR_REQUIRED");
    unit.actor.can_hide_posts = true;
    let hidden = execute(
        &mut unit,
        &CommandKey::new("social-command-0002").unwrap(),
        Change::ModeratePost {
            id: "post-1".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (hidden.id.as_str(), hidden.version, hidden.status),
        ("post-1", 3, "moderated")
    );
}

fn handover_change(date: &str, version: i64) -> Change {
    Change::PublishHandoverPost {
        date: date.into(),
        body: "Handover".into(),
        recipient_ids: vec!["person-1".into()],
        sources: vec![HandoverSource {
            kind: "staff_task".into(),
            id: "task-1".into(),
            source_version: version,
        }],
    }
}

#[tokio::test]
async fn handover_authority_plans_publish_and_exact_replay() {
    let mut unit = Unit::new();
    let receipt = execute(&mut unit, &key(), handover_change("2026-11-24", 3))
        .await
        .unwrap();
    assert_eq!(
        (receipt.id.as_str(), receipt.version, receipt.status),
        ("post-post-draft-social-command-0001", 1, "published")
    );
    match unit.applied.as_ref().unwrap() {
        OwnerPlan::PublishHandoverPost {
            post_id,
            participants,
            sources,
            ..
        } => {
            assert_eq!(post_id, &receipt.id);
            assert_eq!(participants, &vec!["person-1".to_owned()]);
            assert_eq!(
                (sources[0].kind.as_str(), sources[0].id.as_str()),
                ("staff_task", "task-1")
            );
        }
        other => panic!("unexpected plan {other:?}"),
    }
    let mut replayed = Unit::new();
    replayed.replay = Some(receipt.clone());
    assert_eq!(
        execute(&mut replayed, &key(), handover_change("2026-11-24", 3))
            .await
            .unwrap(),
        receipt
    );
    assert!(replayed.applied.is_none());
}

#[tokio::test]
async fn handover_date_and_source_version_drift_reject_before_apply() {
    let mut date_unit = Unit::new();
    let error = execute(&mut date_unit, &key(), handover_change("2026-11-25", 3))
        .await
        .unwrap_err();
    assert_eq!(error.code, "HANDOVER_DATE_CHANGED");
    assert!(date_unit.applied.is_none());

    let mut version_unit = Unit::new();
    version_unit.handover_version = 4;
    let error = execute(&mut version_unit, &key(), handover_change("2026-11-24", 3))
        .await
        .unwrap_err();
    assert_eq!(error.code, "HANDOVER_SOURCE_CHANGED");
    assert!(version_unit.applied.is_none());
}

#[tokio::test]
async fn handover_recipient_access_reject_before_apply() {
    let mut unit = Unit::new();
    unit.handover_access = false;
    let error = execute(&mut unit, &key(), handover_change("2026-11-24", 3))
        .await
        .unwrap_err();
    assert_eq!(error.code, "HANDOVER_RECIPIENT_ACCESS");
    assert!(unit.applied.is_none());
}

#[tokio::test]
async fn handover_deferred_authority_drift_fails_recheck() {
    let mut unit = Unit::new();
    unit.handover_drift = true;
    let error = execute(&mut unit, &key(), handover_change("2026-11-24", 3))
        .await
        .unwrap_err();
    assert_eq!(error.code, "SOCIAL_SOURCE_CHANGED");
    assert!(unit.applied.is_some());
}

#[tokio::test]
async fn exact_replay_skips_apply_but_still_revalidates_current_sources() {
    let mut unit = Unit::new();
    unit.replay = Some(Receipt {
        id: "post-old".into(),
        version: 1,
        status: "published",
    });
    let receipt = execute(
        &mut unit,
        &key(),
        Change::PublishPost {
            body: "Hello".into(),
            audience: Audience::Holding,
            tags: vec![],
            mentions: vec![],
            linked_record: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(receipt.id, "post-old");
    assert!(unit.applied.is_none());
    unit.drift = true;
    let error = execute(
        &mut unit,
        &CommandKey::new("social-command-0002").unwrap(),
        Change::SetReaction {
            post_id: "post-1".into(),
            active: true,
        },
    )
    .await;
    assert!(error.is_err());
}

#[tokio::test]
async fn unreadable_mention_target_fails_before_apply() {
    let mut unit = Unit::new();
    let error = execute(
        &mut unit,
        &key(),
        Change::PublishComment {
            post_id: "post-1".into(),
            body: "Hello".into(),
            parent_comment_id: None,
            comment_upload_id: None,
            mentions: vec![MentionInput {
                kind: MentionKind::Person,
                target_id: "absent".into(),
            }],
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "MENTION_TARGET_NOT_FOUND");
    assert!(unit.applied.is_none());
}
