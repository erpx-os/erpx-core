//! Native Projects member-roster read use case.
//!
//! The repository port owns one bounded read on the caller's unit; the adapter
//! executes the real Company-scoped SQL. This layer carries no SQL, no session
//! and no fallback: it validates the scope, delegates the ordered row read and
//! maps the stored rows into the exact retained `ProjectMemberRow[]` payload.

use crate::members::domain_project_members::{
    ProjectMemberRoster, ProjectMemberScope, ProjectMembers, project_member_rows,
};
use crate::read::domain_project_read::viewer_proof;
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;

pub type ProjectMemberFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait ProjectMemberRepository: Send + Sync {
    fn roster<'a>(
        &'a self,
        scope: &'a ProjectMemberScope,
    ) -> ProjectMemberFuture<'a, ProjectMemberRoster>;
}

/// Read-only query: no command key, receipt, audit or outbox write. The
pub async fn read_project_members<R: ProjectMemberRepository>(
    scope: &ProjectMemberScope,
    repository: &R,
) -> Result<ProjectMembers, BusinessError> {
    let roster = repository.roster(scope).await?;
    let members = project_member_rows(roster.user_ids)?;
    let (is_owner, can_write) = match (&scope.viewer_user_id, &roster.owner_user_id) {
        (Some(viewer), Some(owner)) => viewer_proof(owner, viewer, scope.can_write_records),
        _ => (false, false),
    };
    Ok(ProjectMembers {
        members,
        is_owner,
        can_write,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
    async fn returns_complete_ordered_roster() {
        let scope = ProjectMemberScope::new("company", "project").unwrap();
        let reply = read_project_members(&scope, &Repo(vec!["owner".into(), "member".into()]))
            .await
            .unwrap();
        assert_eq!(reply.members.len(), 2);
        assert_eq!(reply.members[0].user_id, "owner");
        assert_eq!(reply.members[1].user_id, "member");
        assert!(!reply.is_owner);
        assert!(!reply.can_write);
    }

    #[tokio::test]
    async fn viewer_proof_follows_owner_member_and_write_fact() {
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
        let read_only_scope = ProjectMemberScope::new("company", "project")
            .unwrap()
            .with_viewer("owner", false);
        let reply = read_project_members(&read_only_scope, &repo).await.unwrap();
        assert!(reply.is_owner);
        assert!(!reply.can_write);
    }

    #[tokio::test]
    async fn empty_roster_keeps_owner_proof() {
        let repo = Repo(vec![]);
        let owner_scope = ProjectMemberScope::new("company", "project")
            .unwrap()
            .with_viewer("owner", true);
        let reply = read_project_members(&owner_scope, &repo).await.unwrap();
        assert!(reply.members.is_empty());
        assert!(reply.is_owner);
        assert!(reply.can_write);
        let read_only_scope = ProjectMemberScope::new("company", "project")
            .unwrap()
            .with_viewer("owner", false);
        let reply = read_project_members(&read_only_scope, &repo).await.unwrap();
        assert!(reply.members.is_empty());
        assert!(reply.is_owner);
        assert!(!reply.can_write);
        let member_scope = ProjectMemberScope::new("company", "project")
            .unwrap()
            .with_viewer("member", true);
        let reply = read_project_members(&member_scope, &repo).await.unwrap();
        assert!(reply.members.is_empty());
        assert!(!reply.is_owner);
        assert!(!reply.can_write);
    }

    #[tokio::test]
    async fn repository_failure_propagates() {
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
}
