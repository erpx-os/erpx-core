//! Projects handoff work-queue use case.
//!
//! Native successor of the retained TypeScript `projectHandoffWork`
//! composition (`adapters/structure.ts` over `application/structure.ts`).
//! The retained binding convention is deny-to-empty, never an error: the
//! purchase history gate, the `records.read` + `projects` module gate and
//! the current selected-work authority each contribute no rows, and owner
//! 403/404 refusals from the read arrive as an empty list. Any other
//! failure (unavailable source, malformed row) propagates so the Work
//! Projection snapshot can degrade or fail by its own policy.
//!
//! The `projects` module/`!beta` job gates of the retained snapshot are
//! Work Projection binding concerns (it constructs the job); this use case
//! carries the module fact on the actor and denies to empty without it.
//! Row scope (Company, recipient-or-preparer, project owner-or-member) is
//! bound by the repository's owner SQL from the same actor; branch and
//! department never scope these rows, matching the retained read. Rows are
//! returned raw: presentation and the settle-existing purchase downgrade
//! are derived by the caller from the domain row facts.

use crate::handoffs::domain_project_handoff_work::{
    ProjectHandoffWorkActor, ProjectHandoffWorkRow, ProjectsHandoverPurchase, purchase_visible,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::future::Future;
use std::pin::Pin;

pub type ProjectHandoffWorkFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port for the handoff work rows. Implementations execute the lane
/// 27 `HANDOFF_WORK` owner read on the caller's unit with the actor's
/// Company/user scope; they return the visible rows in the plan's order
/// (`COALESCE(decided_at, prepared_at) DESC, id`, limit 200).
pub trait ProjectHandoffWorkRead: Send + Sync {
    fn work_rows<'a>(
        &'a mut self,
        actor: &'a ProjectHandoffWorkActor,
    ) -> ProjectHandoffWorkFuture<'a, Vec<ProjectHandoffWorkRow>>;
}

fn is_owner_refusal(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
}

/// The retained composition: purchase history gate, deny-to-empty actor
/// gate, then the scoped owner rows. Every row is validated before it
/// reaches the caller.
pub async fn project_handoff_work<R: ProjectHandoffWorkRead>(
    repository: &mut R,
    actor: &ProjectHandoffWorkActor,
    purchase: Option<&ProjectsHandoverPurchase>,
) -> Result<Vec<ProjectHandoffWorkRow>, BusinessError> {
    if !purchase_visible(purchase) || actor.work_rows_denied() {
        return Ok(Vec::new());
    }
    let rows = match repository.work_rows(actor).await {
        Ok(rows) => rows,
        Err(error) if is_owner_refusal(&error) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    for row in &rows {
        row.validate_source()?;
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handoffs::domain_project_handoff_work::source_invalid;
    use std::sync::{Arc, Mutex};

    fn actor(
        permissions: &[&str],
        modules: &[&str],
        current: bool,
    ) -> ProjectHandoffWorkActor {
        ProjectHandoffWorkActor {
            user_id: "head".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
            modules: modules.iter().map(|value| (*value).to_owned()).collect(),
            current_authority: current,
            same_person: Arc::new(|value| value == "head"),
        }
    }

    fn allowed() -> ProjectHandoffWorkActor {
        actor(&["records.read", "records.write"], &["projects"], true)
    }

    fn row() -> ProjectHandoffWorkRow {
        ProjectHandoffWorkRow {
            id: "handoff-1".into(),
            version: 1,
            project_id: "project-1".into(),
            recipient_id: "head".into(),
            prepared_by: "owner".into(),
            status: "pending".into(),
            prepared_at: 100,
            decided_at: None,
            title: "Project Alpha".into(),
            lifecycle_status: "handoff_pending".into(),
        }
    }

    struct Fake {
        result: Result<Vec<ProjectHandoffWorkRow>, BusinessError>,
        calls: Mutex<usize>,
    }

    impl Fake {
        fn new(result: Result<Vec<ProjectHandoffWorkRow>, BusinessError>) -> Self {
            Self {
                result,
                calls: Mutex::new(0),
            }
        }
    }

    impl ProjectHandoffWorkRead for Fake {
        fn work_rows<'a>(
            &'a mut self,
            _: &'a ProjectHandoffWorkActor,
        ) -> ProjectHandoffWorkFuture<'a, Vec<ProjectHandoffWorkRow>> {
            *self.calls.lock().unwrap() += 1;
            let result = std::mem::replace(&mut self.result, Ok(Vec::new()));
            Box::pin(async move { result })
        }
    }

    #[tokio::test]
    async fn authorized_actor_returns_owner_rows() {
        let mut fake = Fake::new(Ok(vec![row()]));
        let rows = project_handoff_work(&mut fake, &allowed(), None)
            .await
            .unwrap();
        assert_eq!(rows, vec![row()]);
        assert_eq!(*fake.calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn each_deny_axis_returns_empty_without_reading() {
        let no_history = ProjectsHandoverPurchase {
            new_work: true,
            settle_existing: true,
            history: false,
        };
        for (who, purchase) in [
            (
                actor(&["records.write"], &["projects"], true),
                None,
            ),
            (
                actor(&["records.read"], &["finance"], true),
                None,
            ),
            (
                actor(&["records.read"], &["projects"], false),
                None,
            ),
            (allowed(), Some(&no_history)),
        ] {
            let mut fake = Fake::new(Ok(vec![row()]));
            assert!(
                project_handoff_work(&mut fake, &who, purchase)
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(*fake.calls.lock().unwrap(), 0);
        }
    }

    #[tokio::test]
    async fn owner_refusal_maps_to_empty_and_other_failures_propagate() {
        let mut fake = Fake::new(Err(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "This Project work requires its purchased capability.",
        )));
        assert!(
            project_handoff_work(&mut fake, &allowed(), None)
                .await
                .unwrap()
                .is_empty()
        );

        let mut fake = Fake::new(Err(BusinessError::new(
            FailureKind::NotFound,
            "PROJECT_NOT_FOUND",
            "Project not found.",
        )));
        assert!(
            project_handoff_work(&mut fake, &allowed(), None)
                .await
                .unwrap()
                .is_empty()
        );

        let mut fake = Fake::new(Err(source_invalid()));
        assert_eq!(
            project_handoff_work(&mut fake, &allowed(), None).await,
            Err(source_invalid())
        );
    }

    #[tokio::test]
    async fn malformed_rows_fail_closed() {
        let mut bad = row();
        bad.status = "archived".into();
        let mut fake = Fake::new(Ok(vec![bad]));
        assert_eq!(
            project_handoff_work(&mut fake, &allowed(), None).await,
            Err(source_invalid())
        );
    }

    #[tokio::test]
    async fn empty_owner_read_is_an_empty_queue() {
        let mut fake = Fake::new(Ok(Vec::new()));
        assert!(
            project_handoff_work(&mut fake, &allowed(), None)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(*fake.calls.lock().unwrap(), 1);
    }
}
