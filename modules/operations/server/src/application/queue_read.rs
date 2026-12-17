//! Native Operations queue read use cases. The repository owns only
//! Operations tables; source visibility and people labels remain public ports
//! implemented by composition using the current Records and People owners.
use crate::domain::queue_read::{
    ExceptionView, MAX_EXCEPTIONS, OperationsDetail, OperationsEventRow, OperationsReadActor,
    OperationsWorkspace, PersonOption, QueuePolicyRow, SourceView, WorkspaceData, not_found,
    read_limit, summary, validate_source,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::future::Future;
use std::pin::Pin;

pub type OperationsReadFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait OperationsReadRepository: Send {
    type Error: From<BusinessError> + Send;
    /// Lend the caller's retained serializable unit to
    /// [`OperationsSourceVisibility`] for one source fact call (the same
    /// lending [`crate::application::staff_tasks::StaffTaskRepository`]
    /// uses). A real adapter always returns its own unit; `None` exists
    /// only for owner-local fakes that answer without SQL. The borrow ends
    /// when the source future completes, so the application keeps using
    /// the repository between fact reads and never holds two `&mut` to the
    /// transaction.
    fn connection(&mut self) -> Option<&mut sqlx::PgConnection>;
    fn workspace<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> OperationsReadFuture<'a, WorkspaceData, Self::Error>;
    fn history<'a>(
        &'a mut self,
        exception_id: &'a str,
    ) -> OperationsReadFuture<'a, Vec<OperationsEventRow>, Self::Error>;
}

/// Records/public source port. Returning `Ok(None)` is an expected hidden
/// source (the existing 403/404 visibility contract); transport failures must
/// propagate so the workspace never silently drops an unreadable owner.
/// `unit` is the repository's caller serializable connection lent for this
/// one call; SQL-backed implementations refuse when it is absent instead of
/// fabricating a fact.
pub trait OperationsSourceVisibility {
    type Error: Send;
    fn visible<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        row: &'a crate::domain::queue_read::QueueException,
    ) -> OperationsReadFuture<'a, Option<SourceView>, Self::Error>;
}

/// Collaboration readable-post witness for social-origin staff tasks
/// (the TS `getTask` `readablePost` call; mirrors
/// `StaffTaskSources::readable_post` reduced to a witness). `Ok(Some(()))`
/// proves the actor may currently read the post; `Ok(None)` or a business
/// 403/404 error hides the task (the `visibleSourceRecord` collapse);
/// every other error propagates.
pub trait OperationsReadablePost: Send + Sync {
    fn readable_post<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a crate::domain::staff_tasks::StaffTaskActor,
        post_id: &'a str,
    ) -> OperationsReadFuture<'a, Option<()>, BusinessError>;
}

/// DB-current assignment-grant re-proof for staff tasks (TS
/// `taskGrant` in `visibleSourceRecord`: the registered Records plan
/// `records_rd_source_policy_assignment_grant` binds
/// `[assignment, company, user, role, now, now]` and requires the
/// assignment active, the principal active, and `records.read` on the
/// role). `Ok(true)` proves the selected assignment is still current
/// in the database; `Ok(false)` hides the task; errors propagate
/// unchanged. The default refuses loudly until composition mounts the
/// Records plan execution — records' public surface does not yet
/// re-export `native_records_read_sql::{read_statement,
/// RD_SOURCE_POLICY_ASSIGNMENT_GRANT}`, so the delegate locus is
/// composition (one-line records public export, then execute the plan
/// verbatim renumbered); operations carries the records dependency
/// for the owner-side executor once that export lands.
pub trait OperationsAssignmentGrant: Send + Sync {
    fn assignment_grant<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        assignment_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        role: &'a str,
        now: i64,
    ) -> OperationsReadFuture<'a, bool, BusinessError> {
        let _ = (unit, assignment_id, company_id, user_id, role, now);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "OPERATIONS_ASSIGNMENT_GRANT_SOURCE_REQUIRED",
                "Operations source visibility requires the current Records assignment-grant port, which composition has not mounted.",
            ))
        })
    }
}

/// History-purpose Commercial capability for the support-ticket source
/// read (TS `getSupportTicket` `requirePurchase`, purpose `history`).
pub const SUPPORT_TICKET_CAPABILITY: &str = "support.tickets";
/// History-purpose Commercial capability for the POS sale source read
/// (TS `records-source-facts` `pos.sales` history check).
pub const POS_SALE_CAPABILITY: &str = "pos.sales";
/// History-purpose Commercial capability for the PMS source read
/// (TS `readablePmsSource` `pms.front-desk` history check).
pub const PMS_RECORD_CAPABILITY: &str = "pms.front-desk";
/// History-purpose Commercial capability for project staff tasks
/// (TS `projectTaskPurchaseAccess` `projects.tasks` read).
pub const PROJECT_TASK_CAPABILITY: &str = "projects.tasks";
/// Base history-purpose Commercial capability for ordinary work tasks
/// (TS `workTaskPurchaseAccess` codes).
pub const WORK_TASK_CAPABILITY: &str = "work.actions";
/// Additional history capability when the ordinary task is a routine
/// template task (TS `workTaskPurchaseAccess` template branch).
pub const WORK_TASK_ADVANCED_CAPABILITY: &str = "work.advanced-routines";
/// Additional history capability when the ordinary task's source is
/// native Work Social content (TS `workTaskPurchaseAccess` social
/// branch; the native-post predicate itself is Collaboration-owned).
pub const WORK_TASK_SOCIAL_CAPABILITY: &str = "work.social";

/// Per-kind purchase-history gates for source visibility (TS
/// `visibleSourceRecord` collapse over the owner purchase wrappers:
/// `getSupportTicket`, the POS `records-source-facts` read,
/// `readablePmsSource`, and `getTask`'s
/// `projectTaskPurchaseAccess` / `workTaskPurchaseAccess`). `Ok(false)`
/// hides the proven source; delegate errors propagate unchanged so an
/// unmounted source refuses loudly instead of fabricating a grant
/// (crate precedent: `StaffTaskFactDelegates`). Composition mounts the
/// Commercial catalogue reader here (`purchased_accesses` /
/// `PgCapabilityDecisionReader`, per-kind enforcement modes owned by
/// the respective owner wrappers); until then every gated kind fails
/// with its named `OPERATIONS_*_PURCHASE_SOURCE_REQUIRED` code.
pub trait OperationsPurchaseHistory: Send + Sync {
    fn support_ticket_history<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        company_id: &'a str,
    ) -> OperationsReadFuture<'a, bool, BusinessError> {
        let _ = (unit, company_id);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "OPERATIONS_SUPPORT_PURCHASE_SOURCE_REQUIRED",
                "Operations source visibility requires the current support.tickets purchase-history port, which composition has not mounted.",
            ))
        })
    }

    fn pos_sale_history<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        company_id: &'a str,
    ) -> OperationsReadFuture<'a, bool, BusinessError> {
        let _ = (unit, company_id);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "OPERATIONS_POS_PURCHASE_SOURCE_REQUIRED",
                "Operations source visibility requires the current pos.sales purchase-history port, which composition has not mounted.",
            ))
        })
    }

    fn pms_record_history<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        company_id: &'a str,
    ) -> OperationsReadFuture<'a, bool, BusinessError> {
        let _ = (unit, company_id);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "OPERATIONS_PMS_PURCHASE_SOURCE_REQUIRED",
                "Operations source visibility requires the current pms.front-desk purchase-history port, which composition has not mounted.",
            ))
        })
    }

    /// Project staff tasks only (actual `project_id` present):
    /// proves `projects.tasks` history for the task's project.
    fn project_task_history<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a crate::domain::staff_tasks::StaffTaskActor,
        task: &'a crate::domain::staff_tasks::TaskRow,
    ) -> OperationsReadFuture<'a, bool, BusinessError> {
        let _ = (unit, actor, task);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "OPERATIONS_PROJECT_TASK_PURCHASE_SOURCE_REQUIRED",
                "Operations source visibility requires the current projects.tasks purchase-history port, which composition has not mounted.",
            ))
        })
    }

    /// Ordinary work staff tasks (no `project_id`): proves
    /// `work.actions` history, plus `work.advanced-routines` for
    /// template tasks and `work.social` for native social sources.
    fn work_task_history<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a crate::domain::staff_tasks::StaffTaskActor,
        task: &'a crate::domain::staff_tasks::TaskRow,
    ) -> OperationsReadFuture<'a, bool, BusinessError> {
        let _ = (unit, actor, task);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "OPERATIONS_WORK_TASK_PURCHASE_SOURCE_REQUIRED",
                "Operations source visibility requires the current work task purchase-history port, which composition has not mounted.",
            ))
        })
    }
}

/// Identity/People public recipient reference. Selection is current; this
/// projection grants no assignment or command authority.
pub trait OperationsPeopleDirectory {
    type Error: Send;
    fn people(&mut self) -> OperationsReadFuture<'_, Vec<PersonOption>, Self::Error>;
}

fn people(mut rows: Vec<PersonOption>) -> Result<Vec<PersonOption>, BusinessError> {
    // TS parity: the people read carries no count bound or limit; the
    // sort/dedup and value-shape checks below are retained hardening.
    rows.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then_with(|| left.id.cmp(&right.id))
    });
    rows.dedup_by(|left, right| left.id == right.id);
    if rows
        .iter()
        .any(|row| {
            row.id.is_empty() || row.id.chars().count() > 200 || row.name.chars().count() > 400
        })
    {
        return Err(read_limit(
            "The Operations recipient list contains an invalid value.",
        ));
    }
    Ok(rows)
}

pub async fn operations_workspace<R, V, P>(
    actor: &OperationsReadActor,
    repository: &mut R,
    sources: &mut V,
    people_directory: &mut P,
    now: i64,
) -> Result<OperationsWorkspace, R::Error>
where
    R: OperationsReadRepository,
    V: OperationsSourceVisibility,
    P: OperationsPeopleDirectory,
    R::Error: From<V::Error> + From<P::Error>,
{
    actor.require_read(now)?;
    let mut data = repository
        .workspace(
            &actor.company_id,
            actor.branch_id.as_deref(),
            actor.department_id.as_deref(),
        )
        .await?;
    // TS parity: candidates truncate silently at 200 in SQL, before
    // the visibility fan-out below; repositories that already bounded
    // the read make this a no-op. Policies carry no TS limit or count
    // bound, so they pass through unbounded.
    data.exceptions.truncate(MAX_EXCEPTIONS);
    let mut exceptions = Vec::with_capacity(data.exceptions.len());
    for row in data.exceptions {
        let unit = repository.connection();
        let source = match sources.visible(unit, &row).await {
            Ok(value) => value,
            Err(error) => return Err(R::Error::from(error)),
        };
        let Some(source) = source else {
            continue;
        };
        validate_source(&row, &source, actor)?;
        exceptions.push(ExceptionView { row, source });
    }
    let policies: Vec<QueuePolicyRow> = data.policies;
    let people_rows = match people_directory.people().await {
        Ok(value) => value,
        Err(error) => return Err(R::Error::from(error)),
    };
    let people = people(people_rows)?;
    Ok(OperationsWorkspace {
        summary: summary(&exceptions, now),
        exceptions,
        policies,
        people,
        actor_id: actor.user_id.clone(),
        can_write: actor.can_write(),
        can_review: actor.can_review(),
    })
}

pub async fn operations_detail<R, V, P>(
    actor: &OperationsReadActor,
    repository: &mut R,
    sources: &mut V,
    people_directory: &mut P,
    id: &str,
    now: i64,
) -> Result<OperationsDetail, R::Error>
where
    R: OperationsReadRepository,
    V: OperationsSourceVisibility,
    P: OperationsPeopleDirectory,
    R::Error: From<V::Error> + From<P::Error>,
{
    let workspace = operations_workspace(actor, repository, sources, people_directory, now).await?;
    let row = workspace
        .exceptions
        .iter()
        .find(|view| view.row.id == id)
        .cloned()
        .ok_or_else(not_found)?;
    // TS parity: history reads carry no LIMIT or count bound.
    let history = repository.history(id).await?;
    Ok(OperationsDetail {
        workspace,
        row,
        history,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_bounds_count_unicode_scalars_not_bytes() {
        let person = |id: String, name: String| PersonOption { id, name };
        assert!(people(vec![person("u1".into(), "é".repeat(400))]).is_ok());
        assert!(people(vec![person("u1".into(), "é".repeat(401))]).is_err());
        assert!(people(vec![person("é".repeat(200), "Ann".into())]).is_ok());
        assert!(people(vec![person("é".repeat(201), "Ann".into())]).is_err());
    }
}
