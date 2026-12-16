//! Organization-change work use case.
//!
//! Rust port of the retained TypeScript application
//! (`application/organization-work.ts`): the Holding-scope gate runs
//! before the fresh-assignment revalidation, and both run before any
//! change row is read. A denied reader gets an empty list / `None`,
//! never a widened read.
use crate::domain::organization_work::{
    OrganizationChangeWorkItem, OrganizationChangeWorkRow, can_read_organization_change_scope,
    organization_change_href, organization_change_work_items,
};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;

pub type OrganizationWorkFuture<'a, T, E = BusinessError> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// The actor facts the retained owner reads, projected from the
/// authorized work context. `person_user_ids` carries the retained
/// `iam.personUserIds` aliases for `samePerson`.
#[derive(Clone, Debug)]
pub struct OrganizationWorkActor {
    pub can_manage: bool,
    pub assignment_scope: String,
    pub scope_kind: String,
    pub company_id: String,
    pub user_id: String,
    pub person_user_ids: Vec<String>,
}

impl OrganizationWorkActor {
    /// Retained `samePerson(actor, candidate)`.
    pub fn same_person(&self, candidate: &str) -> bool {
        self.user_id == candidate || self.person_user_ids.iter().any(|id| id == candidate)
    }

    fn scope_allows(&self) -> bool {
        can_read_organization_change_scope(self.can_manage, &self.assignment_scope, &self.scope_kind)
    }
}

pub trait OrganizationWorkRepository: Send {
    type Error: From<BusinessError> + Send;

    /// Retained `organizationChangeAssignmentActive` revalidation.
    fn fresh_assignment<'a>(&'a mut self) -> OrganizationWorkFuture<'a, bool, Self::Error>;

    /// Retained `org_work_read_change_exists` read for the actor Company.
    fn change_exists<'a>(
        &'a mut self,
        id: &'a str,
    ) -> OrganizationWorkFuture<'a, bool, Self::Error>;

    /// Retained `org_work_read_changes` read for the actor Company.
    fn change_rows<'a>(
        &'a mut self,
    ) -> OrganizationWorkFuture<'a, Vec<OrganizationChangeWorkRow>, Self::Error>;
}

async fn can_read<R: OrganizationWorkRepository>(
    repository: &mut R,
    actor: &OrganizationWorkActor,
) -> Result<bool, R::Error> {
    if !actor.scope_allows() {
        return Ok(false);
    }
    Ok(repository.fresh_assignment().await?)
}

/// Retained `canReadOrganizationChanges`.
pub async fn can_read_organization_changes<R: OrganizationWorkRepository>(
    repository: &mut R,
    actor: &OrganizationWorkActor,
) -> Result<bool, R::Error> {
    can_read(repository, actor).await
}

/// Retained `organizationChangeNotificationTarget`: a stale assignment
/// never turns a notification into an access grant.
pub async fn organization_change_notification_target<R: OrganizationWorkRepository>(
    repository: &mut R,
    actor: &OrganizationWorkActor,
    id: &str,
) -> Result<Option<String>, R::Error> {
    if !can_read(repository, actor).await? {
        return Ok(None);
    }
    Ok(repository
        .change_exists(id)
        .await?
        .then(|| organization_change_href(id, &actor.company_id)))
}

/// Retained `organizationChangeWork`.
pub async fn organization_change_work<R: OrganizationWorkRepository>(
    repository: &mut R,
    actor: &OrganizationWorkActor,
) -> Result<Vec<OrganizationChangeWorkItem>, R::Error> {
    if !can_read(repository, actor).await? {
        return Ok(Vec::new());
    }
    let rows = repository.change_rows().await?;
    Ok(organization_change_work_items(
        &rows,
        &actor.user_id,
        &|candidate| actor.same_person(candidate),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::organization_nodes::{
        NodeChangeAction, NodeChangeState, NodeLifecycleKind,
    };

    struct FakeRepository {
        fresh: bool,
        exists: bool,
        rows: Vec<OrganizationChangeWorkRow>,
        fresh_calls: usize,
        exists_calls: usize,
        rows_calls: usize,
    }

    impl OrganizationWorkRepository for FakeRepository {
        type Error = BusinessError;

        fn fresh_assignment<'a>(&'a mut self) -> OrganizationWorkFuture<'a, bool> {
            Box::pin(async move {
                self.fresh_calls += 1;
                Ok(self.fresh)
            })
        }

        fn change_exists<'a>(&'a mut self, _id: &'a str) -> OrganizationWorkFuture<'a, bool> {
            Box::pin(async move {
                self.exists_calls += 1;
                Ok(self.exists)
            })
        }

        fn change_rows<'a>(
            &'a mut self,
        ) -> OrganizationWorkFuture<'a, Vec<OrganizationChangeWorkRow>> {
            Box::pin(async move {
                self.rows_calls += 1;
                Ok(self.rows.clone())
            })
        }
    }

    fn actor(assignment_scope: &str, scope_kind: &str) -> OrganizationWorkActor {
        OrganizationWorkActor {
            can_manage: true,
            assignment_scope: assignment_scope.into(),
            scope_kind: scope_kind.into(),
            company_id: "company-1".into(),
            user_id: "reviewer".into(),
            person_user_ids: Vec::new(),
        }
    }

    fn submitted_row() -> OrganizationChangeWorkRow {
        OrganizationChangeWorkRow {
            id: "change-1".into(),
            company_id: "company-1".into(),
            action: NodeChangeAction::Create,
            node_kind: NodeLifecycleKind::Branch,
            display_name: "North".into(),
            state: NodeChangeState::Submitted,
            requested_by: "requester".into(),
            reason: "Open a northern branch.".into(),
            review_reason: None,
            updated_at: 2,
            same_requester: false,
        }
    }

    #[tokio::test]
    async fn holding_scope_is_required_before_fresh_assignment_or_rows() {
        let mut repository = FakeRepository {
            fresh: true,
            exists: true,
            rows: vec![submitted_row()],
            fresh_calls: 0,
            exists_calls: 0,
            rows_calls: 0,
        };
        let branch_actor = actor("branch", "branch");
        assert!(organization_change_work(&mut repository, &branch_actor)
            .await
            .unwrap()
            .is_empty());
        assert_eq!(repository.fresh_calls, 0);
        assert_eq!(repository.rows_calls, 0);
    }

    #[tokio::test]
    async fn stale_assignment_never_grants_a_notification_target() {
        let mut repository = FakeRepository {
            fresh: false,
            exists: true,
            rows: Vec::new(),
            fresh_calls: 0,
            exists_calls: 0,
            rows_calls: 0,
        };
        let holding = actor("holding", "holding");
        assert_eq!(
            organization_change_notification_target(&mut repository, &holding, "change")
                .await
                .unwrap(),
            None
        );
        assert_eq!(repository.exists_calls, 0);
    }

    #[tokio::test]
    async fn work_item_routes_to_its_company_change_section() {
        let mut repository = FakeRepository {
            fresh: true,
            exists: true,
            rows: vec![submitted_row()],
            fresh_calls: 0,
            exists_calls: 0,
            rows_calls: 0,
        };
        let holding = actor("holding", "holding");
        let items = organization_change_work(&mut repository, &holding)
            .await
            .unwrap();
        assert_eq!(
            items[0].href,
            "/people/organization?view=legacy&company=company-1&tab=changes&changeId=change-1#organization-change-change-1"
        );
        assert!(items[0].can_act);
        assert_eq!(
            organization_change_notification_target(&mut repository, &holding, "change-1")
                .await
                .unwrap(),
            Some(items[0].href.clone())
        );
    }
}
