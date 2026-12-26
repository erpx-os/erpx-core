//! Native Maintenance read use cases. The repository owns the retained
//! serializable source read; these functions only enforce selected read policy
//! and assemble owner presentation facts. They grant no write or purchase.
use crate::domain::read::{
    MaintenanceAssetOption, MaintenanceDetail, MaintenanceDowntimeEvidenceRow,
    MaintenanceNodeOption, MaintenanceOccurrenceRow, MaintenancePersonOption, MaintenancePlanDetail,
    MaintenancePlanEventRow, MaintenancePlanRow, MaintenanceReadActor, MaintenanceWorkEventRow,
    MaintenanceWorkRow, MaintenanceWorkspace,
};
use serde_json::Value;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use std::future::Future;

pub type MaintenanceReadFuture<'a, T, E> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// Retained Executive downtime evidence query. Numbers are the same bounded
/// window/cursor contract; the adapter clamps the row limit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MaintenanceDowntimeQuery {
    pub from: i64,
    pub to: i64,
    pub query: String,
    pub limit: i32,
    pub cursor: Option<MaintenanceDowntimeCursor>,
    pub record_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MaintenanceDowntimeCursor {
    pub ended_at: i64,
    pub id: String,
}

/// Repository queries stay on the caller's retained serializable transaction.
/// Source eligibility is a current People/IAM read, never a submitted label.
pub trait MaintenanceReadRepository: Send {
    type Error: From<BusinessError> + Send;
    fn works(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenanceWorkRow>, Self::Error>;
    fn work<'a>(
        &'a mut self,
        id: &'a str,
    ) -> MaintenanceReadFuture<'a, Option<MaintenanceWorkRow>, Self::Error>;
    fn history<'a>(
        &'a mut self,
        id: &'a str,
    ) -> MaintenanceReadFuture<'a, Vec<MaintenanceWorkEventRow>, Self::Error>;
    fn plans(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenancePlanRow>, Self::Error>;
    fn plan<'a>(
        &'a mut self,
        id: &'a str,
    ) -> MaintenanceReadFuture<'a, Option<MaintenancePlanRow>, Self::Error>;
    fn plan_history<'a>(
        &'a mut self,
        id: &'a str,
    ) -> MaintenanceReadFuture<'a, Vec<MaintenancePlanEventRow>, Self::Error>;
    fn occurrences<'a>(
        &'a mut self,
        id: &'a str,
    ) -> MaintenanceReadFuture<'a, Vec<MaintenanceOccurrenceRow>, Self::Error>;
    fn assets(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenanceAssetOption>, Self::Error>;
    fn people(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenancePersonOption>, Self::Error>;
    fn nodes(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenanceNodeOption>, Self::Error>;
    fn eligible<'a>(
        &'a mut self,
        user_id: &'a str,
        permission: &'a str,
        branch_id: &'a str,
        department_id: Option<&'a str>,
    ) -> MaintenanceReadFuture<'a, bool, Self::Error>;
    fn downtime(
        &mut self,
        query: &MaintenanceDowntimeQuery,
    ) -> MaintenanceReadFuture<'_, Vec<MaintenanceDowntimeEvidenceRow>, Self::Error>;
    fn consumptions<'a>(
        &'a mut self,
        id: &'a str,
    ) -> MaintenanceReadFuture<'a, Vec<Value>, Self::Error>;
    fn spares<'a>(
        &'a mut self,
        branch_id: &'a str,
    ) -> MaintenanceReadFuture<'a, Value, Self::Error>;
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MAINTENANCE_WORK_NOT_FOUND",
        "Maintenance work order not found in this scope.",
    )
}
fn plan_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MAINTENANCE_PLAN_NOT_FOUND",
        "Preventive plan not found in this scope.",
    )
}
fn asset_map(assets: &[MaintenanceAssetOption]) -> std::collections::BTreeMap<&str, (&str, &str)> {
    assets
        .iter()
        .map(|asset| (asset.id.as_str(), (asset.code.as_str(), asset.name.as_str())))
        .collect()
}
fn owner_name(people: &[MaintenancePersonOption], owner: &str) -> Option<String> {
    people
        .iter()
        .find(|person| person.id == owner)
        .map(|person| person.name.clone())
}
async fn fill_work<R: MaintenanceReadRepository>(
    repository: &mut R,
    actor: &MaintenanceReadActor,
    mut row: MaintenanceWorkRow,
    people: &[MaintenancePersonOption],
) -> Result<MaintenanceWorkRow, R::Error> {
    row.owner_name = owner_name(people, &row.owner_id);
    row.owner_eligible = if repository
        .eligible(
            &row.owner_id,
            "records.write",
            &row.branch_id,
            row.department_id.as_deref(),
        )
        .await?
    {
        1
    } else {
        0
    };
    row.can_review = if repository
        .eligible(
            actor.user_id.as_str(),
            "records.review",
            &row.branch_id,
            row.department_id.as_deref(),
        )
        .await?
    {
        1
    } else {
        0
    };
    Ok(row)
}

pub async fn maintenance_workspace<R: MaintenanceReadRepository>(
    actor: &MaintenanceReadActor,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<MaintenanceWorkspace, R::Error> {
    actor.require_read(now)?;
    let mut works = repository.works().await?;
    let assets = repository.assets().await?;
    let people = repository.people().await?;
    let nodes = repository.nodes().await?;
    let assets_by_id = asset_map(&assets);
    let occupied: std::collections::HashSet<String> = works
        .iter()
        .filter(|work| !matches!(work.status.as_str(), "completed" | "cancelled"))
        .map(|work| work.asset_id.clone())
        .collect();
    for work in &mut works {
        if let Some((code, name)) = assets_by_id.get(work.asset_id.as_str()) {
            work.asset_code = (*code).to_owned();
            work.asset_name = (*name).to_owned();
        }
    }
    let mut items = Vec::with_capacity(works.len());
    for work in works {
        items.push(fill_work(repository, actor, work, &people).await?);
    }
    let assets = assets
        .into_iter()
        .filter(|asset| !occupied.contains(asset.id.as_str()))
        .collect();
    Ok(MaintenanceWorkspace {
        items,
        assets,
        people,
        nodes,
        can_create: actor.can_write(),
    })
}

pub async fn maintenance_detail<R: MaintenanceReadRepository>(
    actor: &MaintenanceReadActor,
    repository: &mut R,
    id: &str,
    now: TimestampMillis,
) -> Result<MaintenanceDetail, R::Error> {
    actor.require_read(now)?;
    let mut work = repository.work(id).await?.ok_or_else(not_found)?;
    let workspace = maintenance_workspace(actor, repository, now).await?;
    work = fill_work(repository, actor, work, &workspace.people).await?;
    let branch_id = work.branch_id.clone();
    let spares = repository.spares(&branch_id).await?;
    let consumptions = repository.consumptions(id).await?;
    Ok(MaintenanceDetail {
        history: repository.history(id).await?,
        consumptions,
        spares,
        workspace,
        work,
    })
}

async fn fill_plan<R: MaintenanceReadRepository>(
    repository: &mut R,
    mut plan: MaintenancePlanRow,
    assets: &[MaintenanceAssetOption],
    people: &[MaintenancePersonOption],
) -> Result<MaintenancePlanRow, R::Error> {
    if let Some(asset) = assets.iter().find(|asset| asset.id == plan.asset_id) {
        plan.asset_code = asset.code.clone();
        plan.asset_name = asset.name.clone();
    }
    plan.owner_name = owner_name(people, &plan.owner_id);
    plan.owner_eligible = if repository
        .eligible(
            &plan.owner_id,
            "records.write",
            &plan.branch_id,
            plan.department_id.as_deref(),
        )
        .await?
    {
        1
    } else {
        0
    };
    Ok(plan)
}

pub async fn maintenance_plans<R: MaintenanceReadRepository>(
    actor: &MaintenanceReadActor,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<Vec<MaintenancePlanRow>, R::Error> {
    actor.require_read(now)?;
    let plans = repository.plans().await?;
    let assets = repository.assets().await?;
    let people = repository.people().await?;
    let mut items = Vec::with_capacity(plans.len());
    for plan in plans {
        items.push(fill_plan(repository, plan, &assets, &people).await?);
    }
    Ok(items)
}

pub async fn maintenance_plan_detail<R: MaintenanceReadRepository>(
    actor: &MaintenanceReadActor,
    repository: &mut R,
    id: &str,
    now: TimestampMillis,
) -> Result<MaintenancePlanDetail, R::Error> {
    actor.require_read(now)?;
    let plan = repository.plan(id).await?.ok_or_else(plan_not_found)?;
    let assets = repository.assets().await?;
    let people = repository.people().await?;
    let plan = fill_plan(repository, plan, &assets, &people).await?;
    let asset_version = assets
        .iter()
        .find(|asset| asset.id == plan.asset_id)
        .map(|asset| asset.version);
    Ok(MaintenancePlanDetail {
        actor_id: actor.user_id.as_str().to_owned(),
        can_write: actor.can_write(),
        can_review: actor.can_review(),
        asset_version,
        people,
        history: repository.plan_history(id).await?,
        occurrences: repository.occurrences(id).await?,
        plan,
    })
}

/// Executive/read projection of completed and cancelled downtime windows. The
/// selected read permission, module and scope are re-checked here; the adapter
/// returns the exact bounded owner rows.
pub async fn maintenance_downtime_evidence<R: MaintenanceReadRepository>(
    actor: &MaintenanceReadActor,
    repository: &mut R,
    query: &MaintenanceDowntimeQuery,
    now: TimestampMillis,
) -> Result<Vec<MaintenanceDowntimeEvidenceRow>, R::Error> {
    actor.require_read(now)?;
    repository.downtime(query).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{CompanyId, RecordId, UserId};
    use serde_json::json;

    struct Fake {
        works: Vec<MaintenanceWorkRow>,
        by_id: Option<MaintenanceWorkRow>,
        assets: Vec<MaintenanceAssetOption>,
        consumptions: Vec<Value>,
        spares: Value,
        spares_branch: Option<String>,
    }

    fn work(id: &str, asset_id: &str, status: &str) -> MaintenanceWorkRow {
        MaintenanceWorkRow {
            id: id.into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            department_id: None,
            asset_id: asset_id.into(),
            title: "Inspection".into(),
            priority: "normal".into(),
            status: status.into(),
            owner_id: "owner".into(),
            scheduled_at: None,
            downtime_started_at: None,
            downtime_ended_at: None,
            blocked_reason: None,
            completion_evidence: None,
            resulting_condition: None,
            version: 1,
            created_by: "owner".into(),
            created_at: 0,
            updated_at: 1,
            asset_code: String::new(),
            asset_name: String::new(),
            owner_name: None,
            owner_eligible: 0,
            can_review: 0,
        }
    }

    fn asset(id: &str) -> MaintenanceAssetOption {
        MaintenanceAssetOption {
            id: id.into(),
            code: format!("{id}-code"),
            name: format!("{id}-name"),
            version: 1,
            condition: "good".into(),
            lifecycle_status: "in_service".into(),
        }
    }

    fn actor() -> MaintenanceReadActor {
        MaintenanceReadActor {
            user_id: UserId::new("actor").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: Some(RecordId::new("branch").unwrap()),
            department_id: None,
            permissions: vec!["records.read".into(), "records.write".into()],
            modules: vec!["maintenance".into()],
            expires_at: 2_000_000_000_000,
        }
    }

    impl MaintenanceReadRepository for Fake {
        type Error = BusinessError;

        fn works(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenanceWorkRow>, Self::Error> {
            Box::pin(async move { Ok(self.works.clone()) })
        }
        fn work<'a>(
            &'a mut self,
            id: &'a str,
        ) -> MaintenanceReadFuture<'a, Option<MaintenanceWorkRow>, Self::Error> {
            Box::pin(async move { Ok(self.by_id.clone().filter(|row| row.id == id)) })
        }
        fn history<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> MaintenanceReadFuture<'a, Vec<MaintenanceWorkEventRow>, Self::Error> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn plans(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenancePlanRow>, Self::Error> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn plan<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> MaintenanceReadFuture<'a, Option<MaintenancePlanRow>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
        fn plan_history<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> MaintenanceReadFuture<'a, Vec<MaintenancePlanEventRow>, Self::Error> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn occurrences<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> MaintenanceReadFuture<'a, Vec<MaintenanceOccurrenceRow>, Self::Error> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn assets(
            &mut self,
        ) -> MaintenanceReadFuture<'_, Vec<MaintenanceAssetOption>, Self::Error> {
            Box::pin(async move { Ok(self.assets.clone()) })
        }
        fn people(
            &mut self,
        ) -> MaintenanceReadFuture<'_, Vec<MaintenancePersonOption>, Self::Error> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn nodes(
            &mut self,
        ) -> MaintenanceReadFuture<'_, Vec<MaintenanceNodeOption>, Self::Error> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn eligible<'a>(
            &'a mut self,
            _user_id: &'a str,
            _permission: &'a str,
            _branch_id: &'a str,
            _department_id: Option<&'a str>,
        ) -> MaintenanceReadFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn downtime(
            &mut self,
            _query: &MaintenanceDowntimeQuery,
        ) -> MaintenanceReadFuture<'_, Vec<MaintenanceDowntimeEvidenceRow>, Self::Error> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn consumptions<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> MaintenanceReadFuture<'a, Vec<Value>, Self::Error> {
            Box::pin(async move { Ok(self.consumptions.clone()) })
        }
        fn spares<'a>(
            &'a mut self,
            branch_id: &'a str,
        ) -> MaintenanceReadFuture<'a, Value, Self::Error> {
            self.spares_branch = Some(branch_id.to_owned());
            Box::pin(async move { Ok(self.spares.clone()) })
        }
    }

    fn fake() -> Fake {
        Fake {
            works: vec![
                work("open-work", "asset-a", "in_progress"),
                work("done-work", "asset-b", "completed"),
            ],
            by_id: Some(work("open-work", "asset-a", "in_progress")),
            assets: vec![asset("asset-a"), asset("asset-b"), asset("asset-c")],
            consumptions: vec![json!({"id": "consumption-1", "quantity_milli": 1000})],
            spares: json!({"stock": [{"product_id": "p1"}], "lots": [{"lot_id": "l1"}]}),
            spares_branch: None,
        }
    }

    #[tokio::test]
    async fn workspace_excludes_assets_with_open_work_but_keeps_item_asset_names() {
        let mut repository = fake();
        let workspace = maintenance_workspace(
            &actor(),
            &mut repository,
            TimestampMillis::new(1_700_000_000_000),
        )
        .await
        .unwrap();
        let ids: Vec<&str> = workspace.assets.iter().map(|asset| asset.id.as_str()).collect();
        assert_eq!(ids, vec!["asset-b", "asset-c"]);
        assert_eq!(workspace.items[0].asset_code, "asset-a-code");
        assert_eq!(workspace.items[0].asset_name, "asset-a-name");
    }

    #[tokio::test]
    async fn detail_returns_owner_consumptions_and_spares_and_rejects_missing_work() {
        let mut repository = fake();
        let detail = maintenance_detail(
            &actor(),
            &mut repository,
            "open-work",
            TimestampMillis::new(1_700_000_000_000),
        )
        .await
        .unwrap();
        assert_eq!(
            Value::Array(detail.consumptions),
            json!([{"id": "consumption-1", "quantity_milli": 1000}])
        );
        assert_eq!(
            detail.spares,
            json!({"stock": [{"product_id": "p1"}], "lots": [{"lot_id": "l1"}]})
        );
        assert_eq!(repository.spares_branch.as_deref(), Some("branch"));
        let error = maintenance_detail(
            &actor(),
            &mut repository,
            "missing-work",
            TimestampMillis::new(1_700_000_000_000),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MAINTENANCE_WORK_NOT_FOUND");
    }

    #[tokio::test]
    async fn detail_reads_work_by_id_when_workspace_list_excludes_it() {
        let mut repository = fake();
        repository.works = vec![];
        let detail = maintenance_detail(
            &actor(),
            &mut repository,
            "open-work",
            TimestampMillis::new(1_700_000_000_000),
        )
        .await
        .unwrap();
        assert!(detail.workspace.items.is_empty());
        assert_eq!(detail.work.id, "open-work");
        assert_eq!(
            Value::Array(detail.consumptions),
            json!([{"id": "consumption-1", "quantity_milli": 1000}])
        );
        assert_eq!(repository.spares_branch.as_deref(), Some("branch"));
    }
}
