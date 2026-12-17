//! Injectable source gates, the PostgreSQL hold-rows port, for the
//! owner-side Quality work projection.
//!
//! The projection itself is portable application policy in
//! `application::quality`. This module supplies adapters callers can inject:
//! a closure over facts already read in their unit, a mapped set of per-hold
//! facts for readers that prepared them together with the holds, and the
//! bounded work-rows read composition binds on its own Holding connection.
use crate::adapters::quality_purchase_source::{
    PurchaseAxesResolver, QualityOriginResolver, QualitySourceActor, quality_source_access_pg,
};
use crate::adapters::quality_read::PgQualityRead;
use crate::application::quality::{
    QualityActor, QualityHold, QualityReadRepository, QualitySourceAccess, QualityWork,
    SourceAccess, quality_work_from_workspace,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;

/// Closure-backed source gate. `None` keeps the work item unchanged, matching
/// the retained `qualitySourceAccess` disabled-enforcement branch.
pub struct FnSourceAccess<F> {
    access: F,
}

impl<F> FnSourceAccess<F>
where
    F: Fn(&str) -> Option<QualitySourceAccess> + Send + Sync,
{
    pub fn new(access: F) -> Self {
        Self { access }
    }
}

impl<F> SourceAccess for FnSourceAccess<F>
where
    F: Fn(&str) -> Option<QualitySourceAccess> + Send + Sync,
{
    fn source_access(&self, hold_id: &str) -> Result<Option<QualitySourceAccess>, BusinessError> {
        Ok((self.access)(hold_id))
    }
}

/// Per-hold source facts prepared in the caller's unit. A hold without an
/// entry has no source gate, not a denial.
#[derive(Clone, Debug, Default)]
pub struct MappedSourceAccess {
    pub accesses: BTreeMap<String, Option<QualitySourceAccess>>,
}

impl MappedSourceAccess {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, hold_id: &str, access: Option<QualitySourceAccess>) -> Self {
        self.accesses.insert(hold_id.to_owned(), access);
        self
    }
}

impl SourceAccess for MappedSourceAccess {
    fn source_access(&self, hold_id: &str) -> Result<Option<QualitySourceAccess>, BusinessError> {
        Ok(self.accesses.get(hold_id).cloned().flatten())
    }
}

/// Owner deny-to-empty gate for work rows, in retained order. This mirrors
/// the gate inside `quality_work_from_workspace` (and the retained TypeScript
/// `qualityWork` adapter): no `quality.read`, or a department-scoped actor,
/// contributes no rows. It is deliberately not `require_read`'s fail-closed
/// error: Work Projection's probe contract maps an owner refusal to an empty
/// row list, never an error.
pub fn quality_work_rows_denied(actor: &QualityActor) -> bool {
    !actor.can("quality.read") || actor.department_id.is_some()
}

/// Apply the per-hold source gate to already-read workspace holds. `None`
/// (package enforcement disabled) admits every hold; a resolved fact whose
/// `history` axis is false hides the hold, mirroring the retained
/// `qualityVisibleHolds` filter. The `quality_work_from_workspace`
/// projection applies the same history gate to its items, so callers that
/// project directly (the WorkContext read) never leak history-denied
/// holds. The `new_work` and `settle_existing` axes never filter rows
/// here: `settle_existing == false` is a projection-level downgrade owned
/// by `quality_work_from_workspace`, and `new_work` gates creation, not
/// existing holds. A source-gate error propagates unchanged.
pub fn visible_quality_holds(
    holds: Vec<QualityHold>,
    source_access: &dyn SourceAccess,
) -> Result<Vec<QualityHold>, BusinessError> {
    let mut visible = Vec::with_capacity(holds.len());
    for hold in holds {
        let access = source_access.source_access(&hold.id)?;
        if access.is_some_and(|access| !access.history) {
            continue;
        }
        visible.push(hold);
    }
    Ok(visible)
}

/// Read the typed Quality hold rows for Work Projection on the caller's own
/// connection (the caller owns the Holding transaction; no transaction is
/// opened, locked or committed here).
///
/// Binding contract for composition's `DomainWorkProbe::quality_hold_rows`:
/// the caller opens its serializable unit and completes
/// `lock_quality_read_sources` before its first snapshot, resolves the
/// per-hold `supply.quality` source facts on this same connection (the
/// retained per-hold origin capabilities — advanced, goods-receipt and
/// customer-return — stay the caller's resolution; `None` only when package
/// enforcement is disabled), builds the [`QualityActor`] from its authorized
/// work context, and passes both in. A denied actor (no `quality.read` or a
/// department scope) returns an empty vec without touching the database or
/// the source gate, never an error; company/branch scope binds the workspace
/// read exactly as the owner page does. Same-person facts are never applied
/// or collapsed here: rows keep their raw `created_by`, `last_inspector` and
/// `cancel_requested_by`, and the caller's injected same-person predicate
/// (Work Projection's `QualityWorkAuthority::same_person`, or the owner
/// projection's predicate) decides actionability at the mapping boundary.
// The mapped `settle_existing` downgrade cannot be represented on a hold
// row; consumers that need it must apply `quality_work_from_workspace`.
pub async fn read_quality_hold_rows(
    connection: &mut PgConnection,
    actor: &QualityActor,
    source_access: &dyn SourceAccess,
) -> Result<Vec<QualityHold>, BusinessError> {
    if quality_work_rows_denied(actor) {
        return Ok(Vec::new());
    }
    let mut read = PgQualityRead { connection };
    let data = read
        .workspace(&actor.company_id, actor.branch_id.as_ref())
        .await?;
    visible_quality_holds(data.holds, source_access)
}

/// PostgreSQL adapter for the Quality hold work-rows read, bound to the
/// caller's connection. See [`read_quality_hold_rows`] for the contract.
pub struct PgQualityWork<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgQualityWork<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    pub async fn hold_rows(
        &mut self,
        actor: &QualityActor,
        source_access: &dyn SourceAccess,
    ) -> Result<Vec<QualityHold>, BusinessError> {
        read_quality_hold_rows(&mut *self.connection, actor, source_access).await
    }
}

pub async fn read_quality_work(
    connection: &mut PgConnection,
    actor: &QualityActor,
    source_actor: &QualitySourceActor,
    origin: &mut dyn QualityOriginResolver,
    axes: &dyn PurchaseAxesResolver,
    same_person: &dyn Fn(&str) -> bool,
) -> Result<QualityWork, Error> {
    if quality_work_rows_denied(actor) {
        return Ok(QualityWork { items: Vec::new() });
    }
    let data = {
        let mut read = PgQualityRead { connection };
        read.workspace(&actor.company_id, actor.branch_id.as_ref())
            .await
            .map_err(PgTransactionError::Business)?
    };
    let mut mapped = MappedSourceAccess::new();
    let mut seen = std::collections::BTreeSet::new();
    for hold in &data.holds {
        if !seen.insert(hold.id.as_str().to_owned()) {
            continue;
        }
        let access = quality_source_access_pg(
            connection,
            source_actor,
            Some(hold.id.as_str()),
            origin,
            axes,
        )
        .await?;
        mapped = mapped.with(&hold.id, Some(access));
    }
    quality_work_from_workspace(actor, &data, &mapped, same_person)
        .map_err(PgTransactionError::Business)
}

pub struct PgQualitySourcedWork<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgQualitySourcedWork<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    pub async fn work(
        &mut self,
        actor: &QualityActor,
        source_actor: &QualitySourceActor,
        origin: &mut dyn QualityOriginResolver,
        axes: &dyn PurchaseAxesResolver,
        same_person: &dyn Fn(&str) -> bool,
    ) -> Result<QualityWork, Error> {
        read_quality_work(
            &mut *self.connection,
            actor,
            source_actor,
            origin,
            axes,
            same_person,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::quality::QualityWorkspaceData;
    use crate::domain::quality::HoldStatus;
    use erpx_platform_shared_server::public::{CompanyId, RecordId, UserId};

    fn actor(permissions: &[&str], department: Option<&str>) -> QualityActor {
        QualityActor {
            user_id: UserId::new("inspector").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: Some(RecordId::new("branch").unwrap()),
            department_id: department.map(|value| RecordId::new(value).unwrap()),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn hold(id: &str) -> QualityHold {
        QualityHold {
            id: id.into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            warehouse_id: "warehouse".into(),
            product_id: "product".into(),
            lot_id: None,
            reason: "Damaged packaging".into(),
            due_date: "2026-11-10".into(),
            status: HoldStatus::Held,
            created_by: "alias".into(),
            last_inspector: None,
            last_result: None,
            released_by: None,
            release_reason: None,
            released_at: None,
            version: 1,
            created_at: 0,
            updated_at: 0,
            spec_id: None,
            spec_version: None,
            quantity_scope: "whole".into(),
            held_quantity_milli: Some(1000),
            source_type: None,
            source_id: None,
            cancel_requested_by: None,
            cancel_reason: None,
            cancelled_by: None,
            cancelled_at: None,
            disposition_kind: None,
            disposition_reason: None,
            disposition_requested_by: None,
            disposition_count_id: None,
            disposition_quantity_milli: None,
            disposed_by: None,
            disposed_at: None,
            inspection_count: 0,
        }
    }

    fn access(history: bool, settle_existing: bool, new_work: bool) -> QualitySourceAccess {
        QualitySourceAccess {
            new_work,
            settle_existing,
            history,
            revision: "rev-1".into(),
        }
    }

    #[test]
    fn denied_gate_covers_permission_and_department_scope_only() {
        assert!(quality_work_rows_denied(&actor(&[], None)));
        assert!(quality_work_rows_denied(&actor(
            &["quality.read"],
            Some("department")
        )));
        assert!(!quality_work_rows_denied(&actor(&["quality.read"], None)));
    }

    #[test]
    fn visible_holds_apply_only_the_history_axis_and_keep_raw_person_facts() {
        let holds = vec![hold("hold-1"), hold("hold-2")];
        let mapped = MappedSourceAccess::new()
            .with("hold-1", Some(access(false, true, true)))
            .with("hold-2", Some(access(true, false, false)));
        let visible = visible_quality_holds(holds, &mapped).unwrap();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, "hold-2");
        assert_eq!(visible[0].created_by, "alias");
    }

    #[test]
    fn visible_holds_admit_all_rows_when_enforcement_is_disabled() {
        let open = FnSourceAccess::new(|_| None);
        let visible = visible_quality_holds(vec![hold("hold-1")], &open).unwrap();
        assert_eq!(visible.len(), 1);
    }

    #[test]
    fn visible_holds_propagate_source_errors() {
        struct Failing;
        impl SourceAccess for Failing {
            fn source_access(
                &self,
                _hold_id: &str,
            ) -> Result<Option<QualitySourceAccess>, BusinessError> {
                Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Unavailable,
                    "QUALITY_SOURCE_UNAVAILABLE",
                    "Source facts unavailable.",
                ))
            }
        }
        let error = visible_quality_holds(vec![hold("hold-1")], &Failing).unwrap_err();
        assert_eq!(error.code, "QUALITY_SOURCE_UNAVAILABLE");
    }

    fn work_data(holds: Vec<QualityHold>) -> QualityWorkspaceData {
        QualityWorkspaceData {
            holds,
            hold_products: BTreeMap::new(),
            stock: Vec::new(),
            lots: Vec::new(),
            products: Vec::new(),
            specifications: Vec::new(),
            specification_metrics: Vec::new(),
            alerts: Vec::new(),
        }
    }

    fn work_actor() -> QualityActor {
        actor(&["quality.read", "quality.inspect"], None)
    }

    #[test]
    fn sourced_work_hides_history_denied_and_downgrades_unsettled() {
        let data = work_data(vec![hold("hold-1"), hold("hold-2"), hold("hold-3")]);
        let mapped = MappedSourceAccess::new()
            .with("hold-1", Some(access(false, true, true)))
            .with("hold-2", Some(access(true, false, true)))
            .with("hold-3", Some(access(true, true, true)));
        let work =
            quality_work_from_workspace(&work_actor(), &data, &mapped, &|_| false).unwrap();
        assert_eq!(work.items.len(), 2);
        let downgraded = &work.items[0];
        assert_eq!(downgraded.id, "hold-2");
        assert!(!downgraded.can_act);
        assert_eq!(downgraded.queue, "waiting");
        assert!(!downgraded.relationships.iter().any(|value| value == "approval"));
        let settled = &work.items[1];
        assert_eq!(settled.id, "hold-3");
        assert!(settled.can_act);
        assert_eq!(settled.queue, "todo");
    }

    #[test]
    fn sourced_work_admits_all_when_enforcement_disabled() {
        let data = work_data(vec![hold("hold-1")]);
        let open = FnSourceAccess::new(|_| None);
        let work = quality_work_from_workspace(&work_actor(), &data, &open, &|_| false).unwrap();
        assert_eq!(work.items.len(), 1);
        assert!(work.items[0].can_act);
    }

    #[test]
    fn sourced_work_denied_actor_projects_empty() {
        let data = work_data(vec![hold("hold-1")]);
        let mapped = MappedSourceAccess::new();
        let denied = actor(&[], None);
        let work = quality_work_from_workspace(&denied, &data, &mapped, &|_| false).unwrap();
        assert!(work.items.is_empty());
        let scoped = actor(&["quality.read"], Some("department"));
        let work = quality_work_from_workspace(&scoped, &data, &mapped, &|_| false).unwrap();
        assert!(work.items.is_empty());
    }

    #[test]
    fn sourced_work_same_person_blocks_action() {
        let data = work_data(vec![hold("hold-1")]);
        let mapped = MappedSourceAccess::new().with("hold-1", Some(access(true, true, true)));
        let work = quality_work_from_workspace(&work_actor(), &data, &mapped, &|user| user == "alias")
            .unwrap();
        assert_eq!(work.items.len(), 1);
        assert!(!work.items[0].can_act);
        assert_eq!(work.items[0].relationships, vec!["requested".to_owned()]);
    }

    #[test]
    fn sourced_work_propagates_source_errors() {
        struct Failing;
        impl SourceAccess for Failing {
            fn source_access(
                &self,
                _hold_id: &str,
            ) -> Result<Option<QualitySourceAccess>, BusinessError> {
                Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Unavailable,
                    "QUALITY_SOURCE_UNAVAILABLE",
                    "Source facts unavailable.",
                ))
            }
        }
        let data = work_data(vec![hold("hold-1")]);
        let error =
            quality_work_from_workspace(&work_actor(), &data, &Failing, &|_| false).unwrap_err();
        assert_eq!(error.code, "QUALITY_SOURCE_UNAVAILABLE");
    }
}
