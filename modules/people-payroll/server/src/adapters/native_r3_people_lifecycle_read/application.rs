//! Ports and assembly for `GET .../people/lifecycle`
//! (`peopleLifecycleData` plus its purchased-read wrapper and
//! purchase controls). Gate/read/compute order mirrors the retained
//! application and adapter exactly; the Organization position/node
//! facts, the Identity Access case/preparation/GPO-account/
//! clearance facts, the effective GPO rules and the commercial
//! purchase boundary stay composition ports over the caller's
//! Holding pool (fail-closed until bound, as in sibling slices).
//! Queued-authority re-reads and IAM permission refresh inside the
//! retained wrapper are composition fences — see the lane report.

use super::domain::{
    LifecycleActor, field_bool, field_i64, field_str, require_readable, unavailable, visible,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

pub type LifecycleFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Read purchased-access verdict for one capability (retained
/// `peoplePurchaseControls` minimal shape).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PurchaseAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: i64,
}

/// Commercial purchase fence for the retained purchased read
/// (`checkPurchasedCapability` history) plus the controls read.
/// Composition binds the commercial impl; fail-closed until then.
pub trait LifecyclePurchasePort: Send + Sync {
    fn check<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        capability: &'a str,
        purpose: &'a str,
    ) -> LifecycleFuture<'a, ()>;

    fn access<'a>(
        &'a self,
        _actor: &'a LifecycleActor,
        _capability: &'a str,
    ) -> LifecycleFuture<'a, PurchaseAccess> {
        Box::pin(async move { Err(unavailable()) })
    }
}

pub struct FailClosedLifecyclePurchase;

impl LifecyclePurchasePort for FailClosedLifecyclePurchase {
    fn check<'a>(
        &'a self,
        _actor: &'a LifecycleActor,
        _capability: &'a str,
        _purpose: &'a str,
    ) -> LifecycleFuture<'a, ()> {
        Box::pin(async move { Err(unavailable()) })
    }
}

/// Organization-owned facts (`peopleLifecycleOrganizationFacts`):
/// position packages by position and lifecycle data nodes.
pub trait OrgFactsPort: Send + Sync {
    fn positions<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, Vec<Value>>;
    fn nodes<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, Vec<Value>>;
}

pub struct FailClosedOrgFacts;

fn org_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_ORGANIZATION_UNAVAILABLE",
        "The native organization workspace service is unavailable.",
    )
}

impl OrgFactsPort for FailClosedOrgFacts {
    fn positions<'a>(
        &'a self,
        _actor: &'a LifecycleActor,
        _company_id: &'a str,
    ) -> LifecycleFuture<'a, Vec<Value>> {
        Box::pin(async move { Err(org_unavailable()) })
    }
    fn nodes<'a>(
        &'a self,
        _actor: &'a LifecycleActor,
        _company_id: &'a str,
    ) -> LifecycleFuture<'a, Vec<Value>> {
        Box::pin(async move { Err(org_unavailable()) })
    }
}

/// Identity Access facts (`peopleLifecycleIdentityAccessFacts`):
/// lifecycle cases, preparation rows, GPO accounts and clearance
/// owners.
pub trait IamFactsPort: Send + Sync {
    fn cases<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        hr_view: bool,
    ) -> LifecycleFuture<'a, Vec<Value>>;
    fn preparation<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        company_id: &'a str,
        now_ms: i64,
    ) -> LifecycleFuture<'a, Vec<Value>>;
    fn gpo_accounts<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, Vec<Value>>;
    fn clearance_owners<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        company_id: &'a str,
        now_ms: i64,
    ) -> LifecycleFuture<'a, Vec<Value>>;
}

pub struct FailClosedIamFacts;

impl IamFactsPort for FailClosedIamFacts {
    fn cases<'a>(
        &'a self,
        _actor: &'a LifecycleActor,
        _company_id: &'a str,
        _branch_id: Option<&'a str>,
        _department_id: Option<&'a str>,
        _hr_view: bool,
    ) -> LifecycleFuture<'a, Vec<Value>> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn preparation<'a>(
        &'a self,
        _actor: &'a LifecycleActor,
        _company_id: &'a str,
        _now_ms: i64,
    ) -> LifecycleFuture<'a, Vec<Value>> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn gpo_accounts<'a>(
        &'a self,
        _actor: &'a LifecycleActor,
        _company_id: &'a str,
    ) -> LifecycleFuture<'a, Vec<Value>> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn clearance_owners<'a>(
        &'a self,
        _actor: &'a LifecycleActor,
        _company_id: &'a str,
        _now_ms: i64,
    ) -> LifecycleFuture<'a, Vec<Value>> {
        Box::pin(async move { Err(unavailable()) })
    }
}

/// Effective GPO rules projection (`nativeEffectiveGpoRules` rows:
/// `id`, `position_id`, `connection_id`,
/// `directory_config_status`).
pub trait GpoRulesPort: Send + Sync {
    fn rules<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, Vec<Value>>;
}

pub struct FailClosedGpoRules;

impl GpoRulesPort for FailClosedGpoRules {
    fn rules<'a>(
        &'a self,
        _actor: &'a LifecycleActor,
        _company_id: &'a str,
    ) -> LifecycleFuture<'a, Vec<Value>> {
        Box::pin(async move { Err(unavailable()) })
    }
}

/// People-payroll-owned reads (implemented by `postgres::PgLifecycleRead`
/// over the registered `people_payroll_rd_lifecycle_*` plans).
pub trait LifecycleReadStore: Send + Sync {
    fn packages<'a>(&'a self, company_id: &'a str) -> LifecycleFuture<'a, Vec<Value>>;
    fn settings<'a>(&'a self, company_id: &'a str) -> LifecycleFuture<'a, Option<Value>>;
    fn roster<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, Vec<Value>>;
    fn tasks<'a>(&'a self, company_id: &'a str, hr_view: bool) -> LifecycleFuture<'a, Vec<Value>>;
    fn gpo_jobs<'a>(&'a self, company_id: &'a str) -> LifecycleFuture<'a, Vec<Value>>;
    fn managers<'a>(&'a self, company_id: &'a str) -> LifecycleFuture<'a, Vec<Value>>;
}

fn as_object_mut(row: &mut Value) -> &mut Map<String, Value> {
    if !row.is_object() {
        *row = Value::Object(Map::new());
    }
    row.as_object_mut().expect("object row")
}

fn gpo_directory_status(policies: &[Value]) -> Value {
    if policies.is_empty() {
        return Value::Null;
    }
    if policies
        .iter()
        .any(|policy| field_str(policy, "directory_config_status") == Some("blocked"))
    {
        return json!("blocked");
    }
    if policies
        .iter()
        .all(|policy| field_str(policy, "directory_config_status") == Some("directory_applied"))
    {
        return json!("directory_applied");
    }
    json!("pending")
}

fn it_status(employee: &Value, preparation: &[Value], positions: &[Value]) -> &'static str {
    let engagement_id = field_str(employee, "engagementId");
    let applied: Vec<&Value> = preparation
        .iter()
        .filter(|row| field_str(row, "engagement_id") == engagement_id)
        .collect();
    if applied
        .iter()
        .any(|row| field_str(row, "status") == Some("blocked"))
    {
        return "problem";
    }
    if applied.iter().any(|row| {
        matches!(
            field_str(row, "status"),
            Some("queued" | "running" | "retry")
        ) || field_bool(row, "pending")
    }) {
        return "working";
    }
    let position_id = field_str(employee, "positionId");
    let position = positions
        .iter()
        .find(|row| field_str(row, "id") == position_id);
    let ready = applied.iter().any(|row| {
        let Some(position) = position else {
            return false;
        };
        field_bool(row, "active")
            && field_str(row, "position_id") == Some(position_id.unwrap_or_default())
            && row.get("package_id") == position.get("package_id")
            && row.get("package_revision") == position.get("package_revision")
    });
    if ready { "ready" } else { "waiting" }
}

fn gpo_delivery(
    employee: &Value,
    gpo_by_position: &BTreeMap<String, Vec<Value>>,
    accounts_rows: &[Value],
    jobs_rows: &[Value],
) -> &'static str {
    let policies: &[Value] = match field_str(employee, "positionId") {
        Some(position_id) => gpo_by_position
            .get(position_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]),
        None => &[],
    };
    if field_str(employee, "status") != Some("active") || policies.is_empty() {
        return "none";
    }
    let mut deliveries: Vec<&'static str> = Vec::with_capacity(policies.len());
    for policy in policies {
        if field_str(policy, "directory_config_status") == Some("blocked") {
            deliveries.push("blocked");
            continue;
        }
        let accounts: Vec<&Value> = accounts_rows
            .iter()
            .filter(|account| {
                field_str(account, "person_id") == field_str(employee, "id")
                    && field_str(account, "connection_id") == field_str(policy, "connection_id")
            })
            .collect();
        let jobs: Vec<&Value> = jobs_rows
            .iter()
            .filter(|job| {
                field_str(job, "rule_id") == field_str(policy, "id")
                    && field_str(job, "connection_id") == field_str(policy, "connection_id")
                    && field_str(job, "position_id") == field_str(employee, "positionId")
                    && field_str(job, "person_id") == field_str(employee, "id")
                    && job.get("engagement_id") == employee.get("engagementId")
            })
            .collect();
        if jobs
            .iter()
            .any(|job| field_str(job, "status") == Some("blocked"))
        {
            deliveries.push("blocked");
        } else if accounts.is_empty() {
            deliveries.push("awaiting_identity");
        } else if field_str(policy, "directory_config_status") == Some("directory_applied")
            && accounts.iter().all(|account| {
                jobs.iter().any(|job| {
                    job.get("account_id") == account.get("external_id")
                        && field_str(job, "status") == Some("directory_applied")
                })
            })
        {
            deliveries.push("directory_applied");
        } else {
            deliveries.push("queued");
        }
    }
    if deliveries.contains(&"blocked") {
        "blocked"
    } else if deliveries.contains(&"awaiting_identity") {
        "awaiting_identity"
    } else if deliveries.contains(&"queued") {
        "queued"
    } else {
        "directory_applied"
    }
}

fn settings_view(settings: Option<&Value>, hr_view: bool) -> Value {
    let version = settings
        .and_then(|row| row.get("version"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let definition = settings.and_then(|row| row.get("definition"));
    if hr_view {
        let mut view = json!({
            "version": version,
            "itAssigneeId": Value::Null,
            "onboardingTasks": [],
            "offboardingTasks": [
                "Hand over work and pending approvals",
                "Return assigned equipment",
            ],
        });
        if let Some(definition) = definition.and_then(Value::as_object) {
            as_object_mut(&mut view).extend(
                definition
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
        }
        view
    } else {
        json!({
            "version": version,
            "itAssigneeId": definition
                .and_then(|value| value.get("itAssigneeId"))
                .cloned()
                .unwrap_or(Value::Null),
            "onboardingTasks": [],
            "offboardingTasks": [],
        })
    }
}

fn task_view(task: &Value) -> Value {
    let mut view = task.clone();
    let object = as_object_mut(&mut view);
    object.insert("document_references".to_owned(), Value::Array(Vec::new()));
    if matches!(
        field_str(task, "clearance_type"),
        Some("finance" | "payroll")
    ) {
        object.remove("completion_reason");
    }
    view
}

async fn purchase_controls(
    purchase: &dyn LifecyclePurchasePort,
    actor: &LifecycleActor,
) -> Result<Value, BusinessError> {
    let mut controls = Map::new();
    for (key, capability) in [
        ("directory", "people.directory"),
        ("lifecycle", "people.lifecycle"),
        ("identity", "foundation.identity"),
    ] {
        let access = purchase.access(actor, capability).await?;
        controls.insert(
            key.to_owned(),
            json!({
                "newWork": access.new_work,
                "settleExisting": access.settle_existing,
                "history": access.history,
                "revision": access.revision,
            }),
        );
    }
    Ok(Value::Object(controls))
}

/// Retained `peopleLifecycleData` (adapter wrapper included): the
/// purchased history read for `people.lifecycle` (HR) or
/// `foundation.identity` (non-HR), the application assembly, then
/// the minimal purchase controls.
pub async fn lifecycle_data(
    store: &dyn LifecycleReadStore,
    org: &dyn OrgFactsPort,
    iam: &dyn IamFactsPort,
    gpo: &dyn GpoRulesPort,
    purchase: &dyn LifecyclePurchasePort,
    actor: &LifecycleActor,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    require_readable(actor)?;
    let hr_view = actor.has("people.manage");
    let capability = if hr_view {
        "people.lifecycle"
    } else {
        "foundation.identity"
    };
    purchase.check(actor, capability, "history").await?;

    let company_id = actor.company_id.as_str();
    let mut positions: Vec<Value> = org
        .positions(actor, company_id)
        .await?
        .into_iter()
        .filter(|row| visible(actor, row))
        .collect();
    let gpo_policies = gpo.rules(actor, company_id).await?;
    let mut gpo_by_position: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for position in positions.iter().filter_map(Value::as_object) {
        if let Some(id) = position.get("id").and_then(Value::as_str) {
            gpo_by_position.entry(id.to_owned()).or_default();
        }
    }
    for policy in &gpo_policies {
        if let Some(position_id) = field_str(policy, "position_id") {
            gpo_by_position
                .entry(position_id.to_owned())
                .or_default()
                .push(policy.clone());
        }
    }
    for position in &mut positions {
        let policies = field_str(position, "id")
            .and_then(|id| gpo_by_position.get(id))
            .cloned()
            .unwrap_or_default();
        let mapped = !policies.is_empty();
        as_object_mut(position).insert(
            "gpo".to_owned(),
            json!({
                "mapped": mapped,
                "directoryStatus": gpo_directory_status(&policies),
            }),
        );
    }

    let all_packages = store.packages(company_id).await?;
    let packages: Vec<Value> = if actor.branch_id.is_some() || actor.department_id.is_some() {
        all_packages
            .into_iter()
            .filter(|package| {
                positions
                    .iter()
                    .any(|position| position.get("package_id") == package.get("id"))
            })
            .collect()
    } else {
        all_packages
    };

    let mut cases = iam
        .cases(
            actor,
            company_id,
            actor.branch_id.as_deref(),
            actor.department_id.as_deref(),
            hr_view,
        )
        .await?;
    for case in &mut cases {
        let cutoff = matches!(field_str(case, "status"), Some("scheduled" | "completed"))
            && field_i64(case, "effective_at").is_some_and(|effective| effective <= now_ms);
        as_object_mut(case).insert("cutoffEffective".to_owned(), Value::Bool(cutoff));
    }

    let tasks: Vec<Value> = store
        .tasks(company_id, hr_view)
        .await?
        .into_iter()
        .filter(|task| match field_str(task, "position_id") {
            Some(position_id) => positions
                .iter()
                .any(|position| field_str(position, "id") == Some(position_id)),
            None => {
                if task
                    .get("application_id")
                    .is_some_and(|value| !value.is_null())
                {
                    actor.branch_id.is_none()
                        && actor.department_id.is_none()
                        && actor.has("iam.directory.manage")
                } else {
                    cases
                        .iter()
                        .any(|case| case.get("id") == task.get("case_id"))
                }
            }
        })
        .collect();

    let settings = store.settings(company_id).await?;
    let mut roster = store.roster(actor, company_id).await?;
    let preparation = iam.preparation(actor, company_id, now_ms).await?;
    for employee in &mut roster {
        let status = it_status(employee, &preparation, &positions);
        as_object_mut(employee).insert("itStatus".to_owned(), json!(status));
    }

    let gpo_accounts = iam.gpo_accounts(actor, company_id).await?;
    let gpo_jobs = store.gpo_jobs(company_id).await?;
    for employee in &mut roster {
        let delivery = gpo_delivery(employee, &gpo_by_position, &gpo_accounts, &gpo_jobs);
        as_object_mut(employee).insert("gpoDelivery".to_owned(), json!(delivery));
    }

    let managers = store.managers(company_id).await?;
    let nodes = org.nodes(actor, company_id).await?;
    let clearance_owners = iam.clearance_owners(actor, company_id, now_ms).await?;

    let purchases = purchase_controls(purchase, actor).await?;
    Ok(json!({
        "clearanceOwners": if hr_view { Value::Array(clearance_owners) } else { Value::Array(Vec::new()) },
        "roster": roster,
        "managers": if hr_view { Value::Array(managers) } else { Value::Array(Vec::new()) },
        "nodes": nodes,
        "positions": positions,
        "packages": packages,
        "cases": cases,
        "tasks": tasks.iter().map(task_view).collect::<Vec<Value>>(),
        "settings": settings_view(settings.as_ref(), hr_view),
        "canPrepare": actor.has("iam.directory.manage")
            && actor.branch_id.is_none()
            && actor.department_id.is_none(),
        "canManage": hr_view,
        "canReview": actor.has("iam.manage"),
        "purchases": purchases,
    }))
}

#[cfg(test)]
mod tests {
    use super::super::domain::LifecycleActor;
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    struct FakeStore {
        packages: Vec<Value>,
        settings: Option<Value>,
        roster: Vec<Value>,
        tasks: Vec<Value>,
        gpo_jobs: Vec<Value>,
        managers: Vec<Value>,
    }

    impl LifecycleReadStore for FakeStore {
        fn packages<'a>(&'a self, _company_id: &'a str) -> LifecycleFuture<'a, Vec<Value>> {
            let rows = self.packages.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn settings<'a>(&'a self, _company_id: &'a str) -> LifecycleFuture<'a, Option<Value>> {
            let row = self.settings.clone();
            Box::pin(async move { Ok(row) })
        }
        fn roster<'a>(
            &'a self,
            _actor: &'a LifecycleActor,
            _company_id: &'a str,
        ) -> LifecycleFuture<'a, Vec<Value>> {
            let rows = self.roster.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn tasks<'a>(
            &'a self,
            _company_id: &'a str,
            _hr_view: bool,
        ) -> LifecycleFuture<'a, Vec<Value>> {
            let rows = self.tasks.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn gpo_jobs<'a>(&'a self, _company_id: &'a str) -> LifecycleFuture<'a, Vec<Value>> {
            let rows = self.gpo_jobs.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn managers<'a>(&'a self, _company_id: &'a str) -> LifecycleFuture<'a, Vec<Value>> {
            let rows = self.managers.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    struct FakeOrg {
        positions: Vec<Value>,
        nodes: Vec<Value>,
    }

    impl OrgFactsPort for FakeOrg {
        fn positions<'a>(
            &'a self,
            _actor: &'a LifecycleActor,
            _company_id: &'a str,
        ) -> LifecycleFuture<'a, Vec<Value>> {
            let rows = self.positions.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn nodes<'a>(
            &'a self,
            _actor: &'a LifecycleActor,
            _company_id: &'a str,
        ) -> LifecycleFuture<'a, Vec<Value>> {
            let rows = self.nodes.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    struct FakeIam {
        cases: Vec<Value>,
        preparation: Vec<Value>,
        gpo_accounts: Vec<Value>,
        clearance_owners: Vec<Value>,
    }

    impl IamFactsPort for FakeIam {
        fn cases<'a>(
            &'a self,
            _actor: &'a LifecycleActor,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
            _hr_view: bool,
        ) -> LifecycleFuture<'a, Vec<Value>> {
            let rows = self.cases.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn preparation<'a>(
            &'a self,
            _actor: &'a LifecycleActor,
            _company_id: &'a str,
            _now_ms: i64,
        ) -> LifecycleFuture<'a, Vec<Value>> {
            let rows = self.preparation.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn gpo_accounts<'a>(
            &'a self,
            _actor: &'a LifecycleActor,
            _company_id: &'a str,
        ) -> LifecycleFuture<'a, Vec<Value>> {
            let rows = self.gpo_accounts.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn clearance_owners<'a>(
            &'a self,
            _actor: &'a LifecycleActor,
            _company_id: &'a str,
            _now_ms: i64,
        ) -> LifecycleFuture<'a, Vec<Value>> {
            let rows = self.clearance_owners.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    struct FakeGpo;

    impl GpoRulesPort for FakeGpo {
        fn rules<'a>(
            &'a self,
            _actor: &'a LifecycleActor,
            _company_id: &'a str,
        ) -> LifecycleFuture<'a, Vec<Value>> {
            Box::pin(async move {
                Ok(vec![
                    json!({"id": "rule-1", "position_id": "pos-1", "connection_id": "conn-1", "directory_config_status": "directory_applied"}),
                    json!({"id": "rule-2", "position_id": "pos-2", "connection_id": "conn-1", "directory_config_status": "pending"}),
                ])
            })
        }
    }

    struct FakePurchase;

    impl LifecyclePurchasePort for FakePurchase {
        fn check<'a>(
            &'a self,
            _actor: &'a LifecycleActor,
            _capability: &'a str,
            _purpose: &'a str,
        ) -> LifecycleFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn access<'a>(
            &'a self,
            _actor: &'a LifecycleActor,
            _capability: &'a str,
        ) -> LifecycleFuture<'a, PurchaseAccess> {
            Box::pin(async move {
                Ok(PurchaseAccess {
                    new_work: true,
                    settle_existing: false,
                    history: true,
                    revision: 7,
                })
            })
        }
    }

    fn fixtures() -> (FakeStore, FakeOrg, FakeIam) {
        (
            FakeStore {
                packages: vec![
                    json!({"id": "pkg-1", "version": 1, "published_revision": 2, "definition": {"name": "Base"}}),
                    json!({"id": "pkg-2", "version": 1, "published_revision": 1, "definition": {"name": "Other"}}),
                ],
                settings: Some(json!({
                    "version": 3,
                    "definition": {"itAssigneeId": "it-1", "onboardingTasks": ["Setup laptop"], "offboardingTasks": ["Revoke access"]},
                })),
                roster: vec![
                    json!({"id": "person-1", "name": "Ada", "engagementId": "eng-1", "positionId": "pos-1", "managerPersonId": null, "status": "active"}),
                    json!({"id": "person-2", "name": "Ben", "engagementId": "eng-2", "positionId": "pos-2", "managerPersonId": null, "status": "active"}),
                    json!({"id": "person-3", "name": "Cid", "engagementId": "eng-3", "positionId": null, "managerPersonId": null, "status": "suspended"}),
                ],
                tasks: vec![
                    json!({"id": "task-1", "position_id": "pos-1", "case_id": null, "application_id": null, "clearance_type": "payroll", "completion_reason": "done", "title": "Payroll check"}),
                    json!({"id": "task-2", "position_id": null, "case_id": "case-1", "application_id": null, "clearance_type": "equipment", "completion_reason": "done", "title": "Kit"}),
                    json!({"id": "task-3", "position_id": "pos-9", "case_id": null, "application_id": null, "clearance_type": null, "title": "Elsewhere"}),
                ],
                gpo_jobs: vec![
                    json!({"position_id": "pos-1", "person_id": "person-1", "engagement_id": "eng-1", "account_id": "acct-1", "status": "directory_applied", "connection_id": "conn-1", "rule_id": "rule-1"}),
                ],
                managers: vec![json!({"id": "person-9", "name": "Mia"})],
            },
            FakeOrg {
                positions: vec![
                    json!({"id": "pos-1", "title": "Engineer", "version": 1, "requirements": "x", "package_id": "pkg-1", "package_revision": 2, "branch_id": "br-1", "department_id": null, "level_id": "lvl-1", "active": 1}),
                    json!({"id": "pos-2", "title": "Designer", "version": 1, "requirements": "x", "package_id": "pkg-2", "package_revision": 1, "branch_id": "br-1", "department_id": null, "level_id": "lvl-2", "active": 1}),
                    json!({"id": "pos-3", "title": "Hidden", "version": 1, "requirements": "x", "package_id": null, "package_revision": null, "branch_id": "br-9", "department_id": null, "level_id": "lvl-1", "active": 1}),
                ],
                nodes: vec![json!({"id": "node-1", "name": "HQ", "kind": "branch"})],
            },
            FakeIam {
                cases: vec![
                    json!({"id": "case-1", "status": "scheduled", "effective_at": 1000}),
                    json!({"id": "case-2", "status": "draft", "effective_at": 1000}),
                ],
                preparation: vec![
                    json!({"engagement_id": "eng-1", "position_id": "pos-1", "package_id": "pkg-1", "package_revision": 2, "active": true, "status": "completed", "pending": false}),
                    json!({"engagement_id": "eng-2", "position_id": "pos-2", "package_id": "pkg-2", "package_revision": 1, "active": false, "status": "blocked", "pending": false}),
                ],
                gpo_accounts: vec![
                    json!({"person_id": "person-1", "connection_id": "conn-1", "external_id": "acct-1"}),
                ],
                clearance_owners: vec![
                    json!({"id": "user-1", "name": "Ada", "payroll": true, "finance": false, "equipment": false}),
                ],
            },
        )
    }

    #[tokio::test]
    async fn assembly_mirrors_retained_hr_view() {
        let (store, org, iam) = fixtures();
        let actor = LifecycleActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            permissions: vec![
                "people.manage".into(),
                "iam.directory.manage".into(),
                "iam.manage".into(),
            ],
            branch_id: Some("br-1".into()),
            ..Default::default()
        };
        let data = lifecycle_data(&store, &org, &iam, &FakeGpo, &FakePurchase, &actor, 2000)
            .await
            .unwrap();

        // Branch-scoped packages keep only positioned packages.
        assert_eq!(data["packages"].as_array().unwrap().len(), 2);
        // pos-3 is outside the branch scope; gpo projections attach.
        assert_eq!(data["positions"].as_array().unwrap().len(), 2);
        assert_eq!(
            data["positions"][0]["gpo"],
            json!({"mapped": true, "directoryStatus": "directory_applied"})
        );
        assert_eq!(
            data["positions"][1]["gpo"],
            json!({"mapped": true, "directoryStatus": "pending"})
        );
        // cutoffEffective only for scheduled/completed at or before now.
        assert_eq!(data["cases"][0]["cutoffEffective"], json!(true));
        assert_eq!(data["cases"][1]["cutoffEffective"], json!(false));
        // task-3's position is not visible; payroll completion reason drops.
        let tasks = data["tasks"].as_array().unwrap();
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0]["document_references"], json!([]));
        assert!(tasks[0].get("completion_reason").is_none());
        assert_eq!(tasks[1]["completion_reason"], json!("done"));
        // settings: HR defaults overridden by the stored definition.
        assert_eq!(data["settings"]["version"], json!(3));
        assert_eq!(data["settings"]["itAssigneeId"], json!("it-1"));
        assert_eq!(data["settings"]["onboardingTasks"], json!(["Setup laptop"]));
        // roster derivations.
        let roster = data["roster"].as_array().unwrap();
        assert_eq!(roster[0]["itStatus"], json!("ready"));
        assert_eq!(roster[0]["gpoDelivery"], json!("directory_applied"));
        assert_eq!(roster[1]["itStatus"], json!("problem"));
        assert_eq!(roster[1]["gpoDelivery"], json!("awaiting_identity"));
        assert_eq!(roster[2]["itStatus"], json!("waiting"));
        assert_eq!(roster[2]["gpoDelivery"], json!("none"));
        // HR view keeps managers + clearance owners; controls present.
        assert_eq!(data["managers"].as_array().unwrap().len(), 1);
        assert_eq!(data["clearanceOwners"].as_array().unwrap().len(), 1);
        assert_eq!(data["canPrepare"], json!(false));
        assert_eq!(data["canManage"], json!(true));
        assert_eq!(data["canReview"], json!(true));
        assert_eq!(data["purchases"]["lifecycle"]["history"], json!(true));
        assert_eq!(data["purchases"]["identity"]["revision"], json!(7));
    }

    #[tokio::test]
    async fn non_hr_view_hides_management_facts() {
        let (store, org, iam) = fixtures();
        let actor = LifecycleActor {
            company_id: "acme-co".into(),
            user_id: "user-2".into(),
            permissions: vec!["iam.read".into()],
            ..Default::default()
        };
        let data = lifecycle_data(&store, &org, &iam, &FakeGpo, &FakePurchase, &actor, 2000)
            .await
            .unwrap();
        // Company scope keeps every package and position.
        assert_eq!(data["packages"].as_array().unwrap().len(), 2);
        assert_eq!(data["positions"].as_array().unwrap().len(), 3);
        assert_eq!(data["managers"], json!([]));
        assert_eq!(data["clearanceOwners"], json!([]));
        assert_eq!(data["settings"]["itAssigneeId"], json!("it-1"));
        assert_eq!(data["settings"]["onboardingTasks"], json!([]));
        assert_eq!(data["settings"]["offboardingTasks"], json!([]));
        assert_eq!(data["canManage"], json!(false));
    }

    #[tokio::test]
    async fn unreadable_actor_fails_before_ports() {
        let (store, org, iam) = fixtures();
        let actor = LifecycleActor {
            company_id: "acme-co".into(),
            user_id: "user-3".into(),
            ..Default::default()
        };
        let error = lifecycle_data(&store, &org, &iam, &FakeGpo, &FakePurchase, &actor, 2000)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        let _ = Arc::new(());
    }
}
