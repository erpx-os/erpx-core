//! Brand identity read use cases. The workspace is assembled from one retained
//! authorization unit; no deserialized actor or cached authority is accepted.
use crate::adapters::identity_use_cases::BrandActor;
use crate::domain::identity::{
    ActiveBrandIdentity, ActiveBrandIdentityRow, BrandCategoryLock, BrandDraft, BrandIdentityEvent,
    BrandIdentityWorkspace, BrandMediaOption, BrandPublished, LegacyBrand,
};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;

pub trait PublishedBrandIdentityPorts {
    type Error: From<BusinessError> + Send;

    fn available(&mut self) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    fn active_row(
        &mut self,
    ) -> impl Future<Output = Result<Option<ActiveBrandIdentityRow>, Self::Error>> + Send;
}

/// Read the active identity only where the version table exists. An absent
/// relation means this Holding has no Brand identity lifecycle yet.
pub async fn read_published_brand_identity<P: PublishedBrandIdentityPorts>(
    ports: &mut P,
) -> Result<Option<ActiveBrandIdentity>, P::Error> {
    if !ports.available().await? {
        return Ok(None);
    }
    let row = ports.active_row().await?;
    match row {
        Some(row) => Ok(Some(row.into_identity()?)),
        None => Ok(None),
    }
}

pub trait BrandIdentityReadPorts {
    type Error: From<BusinessError> + Send;

    fn actor(&self) -> &BrandActor;
    fn authorize(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn drafts(
        &mut self,
        include_others: bool,
    ) -> impl Future<Output = Result<Vec<BrandDraft>, Self::Error>> + Send;
    fn versions(&mut self)
    -> impl Future<Output = Result<Vec<BrandPublished>, Self::Error>> + Send;
    fn locks(&mut self)
    -> impl Future<Output = Result<Vec<BrandCategoryLock>, Self::Error>> + Send;
    fn history(
        &mut self,
    ) -> impl Future<Output = Result<Vec<BrandIdentityEvent>, Self::Error>> + Send;
    fn active(
        &mut self,
    ) -> impl Future<Output = Result<Option<ActiveBrandIdentity>, Self::Error>> + Send;
    fn legacy(&mut self) -> impl Future<Output = Result<LegacyBrand, Self::Error>> + Send;
    fn media(&mut self) -> impl Future<Output = Result<Vec<BrandMediaOption>, Self::Error>> + Send;
}

/// Read the Brand workspace exactly as the selected role may see it. History is
/// retained Company evidence but is only disclosed to identity managers.
pub async fn read_brand_identity_workspace<P: BrandIdentityReadPorts>(
    ports: &mut P,
) -> Result<BrandIdentityWorkspace, P::Error> {
    ports.authorize().await?;
    let actor = ports.actor();
    let actor_id = actor.user_id().to_owned();
    let can_manage = actor.can_manage();
    let can_lock = actor.can_lock();
    let drafts = ports.drafts(can_manage).await?;
    let versions = ports.versions().await?;
    let locks = ports.locks().await?;
    let history = ports.history().await?;
    let active = ports.active().await?;
    let legacy = ports.legacy().await?;
    let media = ports.media().await?;
    let initial = match &active {
        Some(active) => active.identity.clone(),
        None => crate::domain::identity::BrandIdentity {
            identity: crate::domain::identity::IdentitySection {
                short_name: legacy.short_name,
                tagline: String::new(),
            },
            visual: crate::domain::identity::VisualSection {
                accent_color: legacy.accent_color,
                logo_publication_id: None,
            },
        },
    };
    Ok(BrandIdentityWorkspace {
        drafts,
        versions,
        locks,
        history: if can_manage { history } else { Vec::new() },
        active,
        initial,
        media,
        actor_id,
        can_manage,
        can_lock,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::identity::{
        ActiveBrandIdentity, ActiveBrandIdentityRow, BrandIdentity, IdentitySection,
        VisualSection,
    };
    use erpx_platform_shared_server::public::{
        AssignmentId, BusinessError, CompanyId, FailureKind, UserId,
    };
    use erpx_workflow_server::public::commands::{
        CommandActor, CommandField, CommandJson, WorkAuthority,
    };

    fn actor(permissions: &[&str]) -> BrandActor {
        BrandActor::new(
            "h001",
            CommandActor {
                user_id: UserId::new("owner").unwrap(),
                assignment_id: AssignmentId::new("assign-1").unwrap(),
                role: "holding_owner".into(),
                company_id: CompanyId::new("company").unwrap(),
                branch_id: CommandField::Omitted,
                department_id: CommandField::Omitted,
                authority: CommandField::Value(WorkAuthority {
                    session_id: "session".into(),
                    revision: 1,
                    assignment_version: 1,
                }),
                iam: CommandField::Value(
                    CommandJson::parse(
                        r#"{"roleRevision":1,"identityVersion":1,"permissions":[],"grantablePermissions":[],"principalId":"principal","personId":null,"personUserIds":[],"freshUntil":null}"#,
                    )
                    .unwrap(),
                ),
                assignment_scope_kind: "holding".into(),
                assignment_scope_node_id: None,
            },
            vec!["brand".into()],
            permissions.iter().map(|p| p.to_string()).collect(),
        )
    }

    fn identity(short: &str, accent: &str) -> BrandIdentity {
        BrandIdentity {
            identity: IdentitySection {
                short_name: short.into(),
                tagline: "Tag".into(),
            },
            visual: VisualSection {
                accent_color: accent.into(),
                logo_publication_id: None,
            },
        }
    }

    fn active() -> ActiveBrandIdentity {
        ActiveBrandIdentity {
            id: "ver-1".into(),
            company_id: "company".into(),
            revision: 5,
            identity_json: "{}".into(),
            draft_id: "draft-1".into(),
            draft_version: 2,
            created_by: "owner".into(),
            published_by: "owner".into(),
            published_at: 9,
            active_version: 1,
            identity: identity("Published", "#445566"),
        }
    }

    struct FakeRead {
        actor: BrandActor,
        fail_authorize: bool,
        drafts_seen: Option<bool>,
        active: Option<ActiveBrandIdentity>,
    }

    impl BrandIdentityReadPorts for FakeRead {
        type Error = BusinessError;
        fn actor(&self) -> &BrandActor {
            &self.actor
        }
        async fn authorize(&mut self) -> Result<(), BusinessError> {
            if self.fail_authorize {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "TEST_FORBIDDEN",
                    "Denied.",
                ))
            } else {
                Ok(())
            }
        }
        async fn drafts(&mut self, include_others: bool) -> Result<Vec<BrandDraft>, BusinessError> {
            self.drafts_seen = Some(include_others);
            Ok(vec![])
        }
        async fn versions(&mut self) -> Result<Vec<BrandPublished>, BusinessError> {
            Ok(vec![])
        }
        async fn locks(&mut self) -> Result<Vec<BrandCategoryLock>, BusinessError> {
            Ok(vec![])
        }
        async fn history(&mut self) -> Result<Vec<BrandIdentityEvent>, BusinessError> {
            Ok(vec![BrandIdentityEvent {
                id: "evt-1".into(),
                company_id: "company".into(),
                record_id: "draft-1".into(),
                action: "brand.saved".into(),
                version: 1,
                actor_id: "owner".into(),
                reason: String::new(),
                details_json: "{}".into(),
                created_at: 1,
            }])
        }
        async fn active(&mut self) -> Result<Option<ActiveBrandIdentity>, BusinessError> {
            Ok(self.active.clone())
        }
        async fn legacy(&mut self) -> Result<LegacyBrand, BusinessError> {
            Ok(LegacyBrand {
                short_name: "Legacy".into(),
                accent_color: "#112233".into(),
            })
        }
        async fn media(&mut self) -> Result<Vec<BrandMediaOption>, BusinessError> {
            Ok(vec![])
        }
    }

    #[tokio::test]
    async fn manager_sees_history_all_drafts_and_active_initial() {
        let mut ports = FakeRead {
            actor: actor(&["organization.manage"]),
            fail_authorize: false,
            drafts_seen: None,
            active: Some(active()),
        };
        let workspace = read_brand_identity_workspace(&mut ports).await.unwrap();
        assert!(workspace.can_manage);
        assert!(!workspace.can_lock);
        assert_eq!(ports.drafts_seen, Some(true));
        assert_eq!(workspace.history.len(), 1);
        assert_eq!(workspace.initial, identity("Published", "#445566"));
        assert_eq!(workspace.actor_id, "owner");
    }

    #[tokio::test]
    async fn viewer_history_withheld_and_legacy_initial() {
        let mut ports = FakeRead {
            actor: actor(&[]),
            fail_authorize: false,
            drafts_seen: None,
            active: None,
        };
        let workspace = read_brand_identity_workspace(&mut ports).await.unwrap();
        assert!(!workspace.can_manage);
        assert!(!workspace.can_lock);
        assert_eq!(ports.drafts_seen, Some(false));
        assert!(workspace.history.is_empty());
        assert_eq!(workspace.initial.identity.short_name, "Legacy");
        assert_eq!(workspace.initial.identity.tagline, "");
        assert_eq!(workspace.initial.visual.accent_color, "#112233");
        assert_eq!(workspace.initial.visual.logo_publication_id, None);
    }

    #[tokio::test]
    async fn owner_can_lock_and_authorize_failure_short_circuits() {
        let mut ports = FakeRead {
            actor: actor(&["company.owner"]),
            fail_authorize: false,
            drafts_seen: None,
            active: None,
        };
        let workspace = read_brand_identity_workspace(&mut ports).await.unwrap();
        assert!(workspace.can_lock);
        assert!(!workspace.can_manage);
        ports.fail_authorize = true;
        ports.drafts_seen = None;
        let error = read_brand_identity_workspace(&mut ports).await.unwrap_err();
        assert_eq!(error.code, "TEST_FORBIDDEN");
        assert_eq!(ports.drafts_seen, None);
    }

    struct FakePublished {
        available: bool,
        row_calls: usize,
        row: Option<ActiveBrandIdentityRow>,
    }

    impl PublishedBrandIdentityPorts for FakePublished {
        type Error = BusinessError;
        async fn available(&mut self) -> Result<bool, BusinessError> {
            Ok(self.available)
        }
        async fn active_row(
            &mut self,
        ) -> Result<Option<ActiveBrandIdentityRow>, BusinessError> {
            self.row_calls += 1;
            Ok(self.row.clone())
        }
    }

    fn row(json: &str) -> ActiveBrandIdentityRow {
        ActiveBrandIdentityRow {
            id: "ver-1".into(),
            company_id: "company".into(),
            revision: 5,
            identity_json: json.into(),
            draft_id: "draft-1".into(),
            draft_version: 2,
            created_by: "owner".into(),
            published_by: "owner".into(),
            published_at: 9,
            active_version: 1,
        }
    }

    #[tokio::test]
    async fn published_read_skips_row_when_table_absent() {
        let mut ports = FakePublished {
            available: false,
            row_calls: 0,
            row: Some(row("{}")),
        };
        assert!(read_published_brand_identity(&mut ports).await.unwrap().is_none());
        assert_eq!(ports.row_calls, 0);
    }

    #[tokio::test]
    async fn published_read_maps_row_and_rejects_drift() {
        let valid = r##"{"identity":{"shortName":"Acme","tagline":""},"visual":{"accentColor":"#3659c9","logoPublicationId":null}}"##;
        let mut ports = FakePublished {
            available: true,
            row_calls: 0,
            row: Some(row(valid)),
        };
        let active = read_published_brand_identity(&mut ports)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(active.revision, 5);
        assert_eq!(active.identity.identity.short_name, "Acme");
        ports.row = None;
        assert!(read_published_brand_identity(&mut ports).await.unwrap().is_none());
        ports.row = Some(row("{}"));
        assert!(read_published_brand_identity(&mut ports).await.is_err());
    }
}
