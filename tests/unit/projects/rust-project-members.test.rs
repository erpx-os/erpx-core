//! Native Projects member-roster read: application port + payload parity.
//!
//! This target needs a `[[test]]` entry in modules/projects/server/Cargo.toml,
//! which is outside the worker allowed paths and is lead-owned. The in-crate
//! `#[cfg(test)]` modules cover the same facts without registration.
use erpx_projects_server::public::project_members::{
    ProjectMemberFuture, ProjectMemberRepository, ProjectMemberRoster, ProjectMemberScope,
    read_project_members,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::json;

struct Repo(Vec<String>);

impl ProjectMemberRepository for Repo {
    fn roster<'a>(
        &'a self,
        _: &'a ProjectMemberScope,
    ) -> ProjectMemberFuture<'a, ProjectMemberRoster> {
        let roster = ProjectMemberRoster {
            user_ids: self.0.clone(),
            owner_user_id: Some("owner".into()),
        };
        Box::pin(async move { Ok(roster) })
    }
}

#[tokio::test]
async fn member_roster_matches_retained_wire_payload() {
    let scope = ProjectMemberScope::new("company", "project").unwrap();
    let reply = read_project_members(
        &scope,
        &Repo(vec!["owner".into(), "member".into(), "reviewer".into()]),
    )
    .await
    .unwrap();
    assert_eq!(
        serde_json::to_value(reply.members).unwrap(),
        json!([
            {"user_id": "owner"},
            {"user_id": "member"},
            {"user_id": "reviewer"}
        ])
    );
    assert!(!reply.is_owner);
    assert!(!reply.can_write);
}

#[tokio::test]
async fn member_viewer_proof_follows_owner_and_write_fact() {
    let repo = Repo(vec!["owner".into(), "member".into()]);
    let owner_scope = ProjectMemberScope::new("company", "project")
        .unwrap()
        .with_viewer("owner", true);
    let reply = read_project_members(&owner_scope, &repo).await.unwrap();
    assert!(reply.is_owner);
    assert!(reply.can_write);
    let member_scope = ProjectMemberScope::new("company", "project")
        .unwrap()
        .with_viewer("member", true);
    let reply = read_project_members(&member_scope, &repo).await.unwrap();
    assert!(!reply.is_owner);
    assert!(!reply.can_write);
}

#[tokio::test]
async fn invalid_stored_identity_fails_closed() {
    let scope = ProjectMemberScope::new("company", "project").unwrap();
    let error = read_project_members(&scope, &Repo(vec!["bad\nid".into()]))
        .await
        .unwrap_err();
    assert_eq!(error.code, "PROJECT_MEMBERS_SOURCE_INVALID");
}

#[tokio::test]
async fn repository_failure_propagates_without_fallback() {
    struct Broken;
    impl ProjectMemberRepository for Broken {
        fn roster<'a>(
            &'a self,
            _: &'a ProjectMemberScope,
        ) -> ProjectMemberFuture<'a, ProjectMemberRoster> {
            Box::pin(async { Err(BusinessError::invalid("BROKEN", "broken")) })
        }
    }
    let scope = ProjectMemberScope::new("company", "project").unwrap();
    assert_eq!(
        read_project_members(&scope, &Broken).await.unwrap_err().code,
        "BROKEN"
    );
}
