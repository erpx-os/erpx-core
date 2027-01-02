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

pub struct MaintenanceWorkPage {
    pub items: Vec<MaintenanceWorkRow>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MaintenanceWorkFilter {
    pub cursor: Option<String>,
    pub paged: bool,
}

const MAINTENANCE_WORK_FILTER_MAX_LEN: usize = 200;

fn work_cursor_invalid() -> BusinessError {
    BusinessError::invalid(
        "MAINTENANCE_WORK_FILTER_INVALID",
        "Use a current Maintenance work page cursor.",
    )
}

fn work_cursor_point(raw: &str) -> Result<(i64, String), BusinessError> {
    if raw.is_empty()
        || raw.trim() != raw
        || raw.chars().count() > MAINTENANCE_WORK_FILTER_MAX_LEN
        || raw.chars().any(char::is_control)
    {
        return Err(work_cursor_invalid());
    }
    let (stamp, id) = raw.split_once(':').ok_or_else(work_cursor_invalid)?;
    let updated_at = stamp.parse::<i64>().map_err(|_| work_cursor_invalid())?;
    if id.is_empty() {
        return Err(work_cursor_invalid());
    }
    Ok((updated_at, id.to_owned()))
}

pub fn encode_work_cursor(updated_at: i64, id: &str) -> String {
    format!("{updated_at}:{id}")
}

impl MaintenanceWorkFilter {
    pub fn with_cursor(mut self, cursor: Option<&str>) -> Result<Self, BusinessError> {
        self.paged = true;
        self.cursor = match cursor {
            None => None,
            Some(raw) => {
                work_cursor_point(raw)?;
                Some(raw.to_owned())
            }
        };
        Ok(self)
    }

    pub fn cursor_point(&self) -> Option<(i64, String)> {
        self.cursor
            .as_deref()
            .and_then(|raw| work_cursor_point(raw).ok())
    }
}

/// Repository queries stay on the caller's retained serializable transaction.
/// Source eligibility is a current People/IAM read, never a submitted label.
pub trait MaintenanceReadRepository: Send {
    type Error: From<BusinessError> + Send;
    fn works(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenanceWorkRow>, Self::Error>;
    fn works_filtered<'a>(
        &'a mut self,
        filter: &'a MaintenanceWorkFilter,
    ) -> MaintenanceReadFuture<'a, MaintenanceWorkPage, Self::Error>;
    fn occupied_asset_ids(
        &mut self,
    ) -> MaintenanceReadFuture<'_, Vec<String>, Self::Error>;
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
        next_cursor: None,
        has_more: false,
    })
}

pub async fn maintenance_workspace_filtered<R: MaintenanceReadRepository>(
    actor: &MaintenanceReadActor,
    repository: &mut R,
    filter: &MaintenanceWorkFilter,
    now: TimestampMillis,
) -> Result<MaintenanceWorkspace, R::Error> {
    actor.require_read(now)?;
    let page = repository.works_filtered(filter).await?;
    let assets = repository.assets().await?;
    let people = repository.people().await?;
    let nodes = repository.nodes().await?;
    let occupied: std::collections::HashSet<String> =
        repository.occupied_asset_ids().await?.into_iter().collect();
    let assets_by_id = asset_map(&assets);
    let mut works = page.items;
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
        next_cursor: page.next_cursor,
        has_more: page.has_more,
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
    let workspace = maintenance_workspace_filtered(
        actor,
        repository,
        &MaintenanceWorkFilter::default().with_cursor(None)?,
        now,
    )
    .await?;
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
        page_cursor: Option<String>,
        page_has_more: bool,
        occupied: Vec<String>,
        downtime_rows: Vec<MaintenanceDowntimeEvidenceRow>,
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
        fn works_filtered<'a>(
            &'a mut self,
            _filter: &'a MaintenanceWorkFilter,
        ) -> MaintenanceReadFuture<'a, MaintenanceWorkPage, Self::Error> {
            Box::pin(async move {
                Ok(MaintenanceWorkPage {
                    items: self.works.clone(),
                    next_cursor: self.page_cursor.clone(),
                    has_more: self.page_has_more,
                })
            })
        }
        fn occupied_asset_ids(
            &mut self,
        ) -> MaintenanceReadFuture<'_, Vec<String>, Self::Error> {
            Box::pin(async move {
                if self.occupied.is_empty() {
                    return Ok(self
                        .works
                        .iter()
                        .filter(|work| !matches!(work.status.as_str(), "completed" | "cancelled"))
                        .map(|work| work.asset_id.clone())
                        .collect());
                }
                Ok(self.occupied.clone())
            })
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
            Box::pin(async move { Ok(self.downtime_rows.clone()) })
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
            page_cursor: None,
            page_has_more: false,
            occupied: Vec::new(),
            downtime_rows: Vec::new(),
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

    #[test]
    fn work_cursor_roundtrips_and_validates() {
        assert_eq!(encode_work_cursor(2, "work:1"), "2:work:1");
        let filter = MaintenanceWorkFilter::default()
            .with_cursor(Some("2:work:1"))
            .expect("minted cursor");
        assert!(filter.paged);
        assert_eq!(filter.cursor_point(), Some((2, "work:1".to_owned())));
        let first = MaintenanceWorkFilter::default()
            .with_cursor(None)
            .expect("first page");
        assert!(first.paged);
        assert_eq!(first.cursor_point(), None);
        let long = format!("2:{}", "x".repeat(200));
        for raw in ["", " x", "x", ":work-1", "2:", "99999999999999999999999:work-1", "2:a\nb"] {
            let err = MaintenanceWorkFilter::default()
                .with_cursor(Some(raw))
                .expect_err("malformed cursor must fail");
            assert_eq!(err.code, "MAINTENANCE_WORK_FILTER_INVALID", "{raw:?}");
        }
        let err = MaintenanceWorkFilter::default()
            .with_cursor(Some(&long))
            .expect_err("overlong cursor must fail");
        assert_eq!(err.code, "MAINTENANCE_WORK_FILTER_INVALID");
    }

    #[tokio::test]
    async fn workspace_filtered_propagates_page_and_occupied_beyond_page() {
        let mut repository = fake();
        repository.works = vec![work("open-work", "asset-a", "in_progress")];
        repository.works.push(work("done-work", "asset-b", "completed"));
        repository.assets = vec![asset("asset-a"), asset("asset-b"), asset("asset-c")];
        repository.page_cursor = Some("1:open-work".to_owned());
        repository.page_has_more = true;
        repository.occupied = vec!["asset-a".to_owned(), "asset-b".to_owned()];
        let workspace = maintenance_workspace_filtered(
            &actor(),
            &mut repository,
            &MaintenanceWorkFilter::default()
                .with_cursor(None)
                .expect("first page"),
            TimestampMillis::new(1_700_000_000_000),
        )
        .await
        .unwrap();
        assert_eq!(workspace.next_cursor.as_deref(), Some("1:open-work"));
        assert!(workspace.has_more);
        let ids: Vec<&str> = workspace.assets.iter().map(|asset| asset.id.as_str()).collect();
        assert_eq!(ids, vec!["asset-c"]);
        let value = workspace.value();
        assert_eq!(value["nextCursor"], json!("1:open-work"));
        assert_eq!(value["hasMore"], json!(true));
        assert_eq!(workspace.items[0].asset_code, "asset-a-code");
    }

    #[tokio::test]
    async fn workspace_value_omits_cursor_fields_when_not_paged() {
        let mut repository = fake();
        let workspace = maintenance_workspace(
            &actor(),
            &mut repository,
            TimestampMillis::new(1_700_000_000_000),
        )
        .await
        .unwrap();
        assert_eq!(workspace.next_cursor, None);
        assert!(!workspace.has_more);
        let value = workspace.value();
        assert!(value.get("nextCursor").is_none());
        assert!(value.get("hasMore").is_none());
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

    #[tokio::test]
    async fn detail_reads_work_by_id_when_workspace_page_has_more() {
        let mut repository = fake();
        repository.works = vec![work("open-work", "asset-a", "in_progress")];
        repository.assets = vec![asset("asset-a"), asset("asset-b"), asset("asset-c")];
        repository.page_cursor = Some("1:open-work".to_owned());
        repository.page_has_more = true;
        repository.occupied = vec!["asset-a".to_owned(), "asset-b".to_owned()];
        let detail = maintenance_detail(
            &actor(),
            &mut repository,
            "open-work",
            TimestampMillis::new(1_700_000_000_000),
        )
        .await
        .unwrap();
        assert_eq!(detail.work.id, "open-work");
        assert_eq!(detail.workspace.items.len(), 1);
        assert_eq!(detail.workspace.next_cursor.as_deref(), Some("1:open-work"));
        assert!(detail.workspace.has_more);
        let ids: Vec<&str> = detail
            .workspace
            .assets
            .iter()
            .map(|asset| asset.id.as_str())
            .collect();
        assert_eq!(ids, vec!["asset-c"]);
        let value = detail.value();
        assert_eq!(value["nextCursor"], json!("1:open-work"));
        assert_eq!(value["hasMore"], json!(true));
    }

    fn downtime_row() -> MaintenanceDowntimeEvidenceRow {
        MaintenanceDowntimeEvidenceRow {
            id: "done-work".into(),
            version: "3".into(),
            status: "completed".into(),
            title: "Inspection".into(),
            asset_code: "asset-b-code".into(),
            asset_name: "asset-b-name".into(),
            downtime_started_at: "1000".into(),
            downtime_ended_at: "2000".into(),
        }
    }

    #[tokio::test]
    async fn downtime_evidence_requires_read_and_returns_persisted_rows() {
        let query = MaintenanceDowntimeQuery {
            from: 0,
            to: 5000,
            query: String::new(),
            limit: 50,
            cursor: None,
            record_id: None,
        };
        let mut denied = actor();
        denied.permissions = vec!["records.write".into()];
        let mut repository = fake();
        repository.downtime_rows = vec![downtime_row()];
        let err = maintenance_downtime_evidence(
            &denied,
            &mut repository,
            &query,
            TimestampMillis::new(1_700_000_000_000),
        )
        .await
        .expect_err("downtime evidence without records.read must fail");
        assert_eq!(err.code, "PERMISSION_REQUIRED");
        let rows = maintenance_downtime_evidence(
            &actor(),
            &mut repository,
            &query,
            TimestampMillis::new(1_700_000_000_000),
        )
        .await
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].status, "completed");
        assert_eq!(rows[0].downtime_started_at, "1000");
        assert_eq!(rows[0].downtime_ended_at, "2000");
        assert_eq!(rows[0].value()["asset_code"], json!("asset-b-code"));
    }

    #[tokio::test]
    async fn detail_preserves_blocked_state_and_open_downtime() {
        let mut blocked = work("blocked-work", "asset-a", "blocked");
        blocked.blocked_reason = Some("Waiting on seal".into());
        blocked.downtime_started_at = Some(1000);
        blocked.version = 3;
        let mut repository = fake();
        repository.by_id = Some(blocked);
        let detail = maintenance_detail(
            &actor(),
            &mut repository,
            "blocked-work",
            TimestampMillis::new(1_700_000_000_000),
        )
        .await
        .unwrap();
        assert_eq!(detail.work.status, "blocked");
        assert_eq!(detail.work.blocked_reason.as_deref(), Some("Waiting on seal"));
        assert_eq!(detail.work.downtime_started_at, Some(1000));
        assert_eq!(detail.work.downtime_ended_at, None);
        let value = detail.work.value();
        assert_eq!(value["blocked_reason"], json!("Waiting on seal"));
        assert_eq!(value["downtime_started_at"], json!(1000));
        assert!(value["downtime_ended_at"].is_null());
        let mut done = work("blocked-work", "asset-a", "blocked");
        done.status = "completed".into();
        done.blocked_reason = None;
        done.downtime_started_at = Some(1000);
        done.downtime_ended_at = Some(2000);
        done.completion_evidence = Some("Replaced seal".into());
        done.resulting_condition = Some("good".into());
        repository.by_id = Some(done);
        let detail = maintenance_detail(
            &actor(),
            &mut repository,
            "blocked-work",
            TimestampMillis::new(1_700_000_000_000),
        )
        .await
        .unwrap();
        assert_eq!(detail.work.status, "completed");
        assert_eq!(detail.work.downtime_started_at, Some(1000));
        assert_eq!(detail.work.downtime_ended_at, Some(2000));
        assert_eq!(detail.work.completion_evidence.as_deref(), Some("Replaced seal"));
    }
}
