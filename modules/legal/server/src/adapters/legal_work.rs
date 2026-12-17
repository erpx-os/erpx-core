//! Owner-local Legal work-rows port for Work Projection F4.
//!
//! Rust port of the retained TypeScript `legalWork` read
//! (`adapters/legal/integrations.ts` over
//! `application/integrations.ts` `legalWork`, with the enforced
//! purchase stage in `adapters/work-purchases.ts`
//! `filterLegalPurchasedWork`):
//!
//! * gate: no `legal.read` returns an empty bundle without touching
//!   the database — exactly the retained first line. The `!beta`
//!   exemption (the Legal job is never beta-skipped) and the
//!   production `legal` module gate stay Work Projection
//!   job-construction concerns;
//! * sources execute the registered integrations plans verbatim
//!   (resolved through [`plan_legal_read`], renumbered `?` -> `$n`):
//!   records, per-category assigned tasks (fan-out over the ten
//!   feature categories in retained order), and pending approvals,
//!   each selected by the binding-resolved read scope
//!   ([`LegalWorkScope`]: variant + scheduled predicate from the
//!   retained `legalReadScope` / scheduled-feature / engineering
//!   context resolution) and the actor's requester variant
//!   (`legal_requester` role). Visibility binds are the retained
//!   `visibility(actor)` values in retained order;
//! * the enforced purchase filter stays a binding-side execution
//!   (the `legal_rd_work_rows_*` variant plans plus per-kind
//!   purchase flags are composition-owned, exactly as retained);
//!   [`filter_legal_work_rows`] is its pure rewrite stage over the
//!   WP transport bundle: `None` facts leave rows untouched,
//!   present facts set `purchase_can_act`, absent ids drop.
//!
//! No SQL text is retyped here: every statement resolves from the
//! legal read registry by kind.
use crate::adapters::native_read_plan::plan_legal_read;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;

/// Contract version of this work-rows port.
pub const CONTRACT_VERSION: &str = "legal.legal-work.v1";

/// The WorkItem `type` the retained mapper stamps on every row.
pub const LEGAL_WORK_TYPE: &str = "legal";

/// Feature categories fanned out for assigned tasks, in retained
/// `featureSpecs` key order.
pub const LEGAL_TASK_CATEGORIES: [&str; 10] = [
    "case_event",
    "compliance_action",
    "privacy_case",
    "corporate_action",
    "ip_action",
    "counsel_entry",
    "schedule",
    "custody",
    "policy_ack",
    "intake",
];

/// The actor facts both retained owner functions read, projected by
/// the binding from its authorized work context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub role: String,
    pub permissions: Vec<String>,
}

impl LegalWorkActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Retained gate: `legal.read`.
    pub fn can_read(&self) -> bool {
        self.has_permission("legal.read")
    }

    fn is_requester(&self) -> bool {
        self.role == "legal_requester"
    }
}

/// The binding-resolved read variant: which registered plan family
/// the retained `integrationsKind` dispatch selects for this actor
/// and purchase/scheduled context. The binding resolves it exactly
/// as retained (purchase scope `TRUE` ⇒ open; scheduled `TRUE` ⇒
/// enforced/manager by suffix; production rollouts ⇒ *Prod;
/// engineering context ⇒ Eng with dim + scheduled binds).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegalWorkVariant {
    Open,
    Enforced,
    Manager,
    EnforcedProd,
    ManagerProd,
    EngEnforced,
    EngManager,
}

impl LegalWorkVariant {
    fn suffix(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Enforced => "enf",
            Self::Manager => "mgr",
            Self::EnforcedProd => "enf_prod",
            Self::ManagerProd => "mgr_prod",
            Self::EngEnforced | Self::EngManager => "eng",
        }
    }

    fn dim(self) -> Option<&'static str> {
        match self {
            Self::EngEnforced => Some("enf"),
            Self::EngManager => Some("mgr"),
            _ => None,
        }
    }
}

/// The binding-resolved read scope: the selected variant plus, for
/// Eng variants, the scheduled-feature predicate SQL text bound
/// after the dim marker (retained extra binds `[dim, scheduled]`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalWorkScope {
    pub variant: LegalWorkVariant,
    pub scheduled: Option<String>,
}

impl LegalWorkScope {
    pub fn open() -> Self {
        Self {
            variant: LegalWorkVariant::Open,
            scheduled: None,
        }
    }

    fn extra(&self) -> Vec<Value> {
        match self.variant.dim() {
            Some(dim) => vec![
                Value::String(dim.to_owned()),
                self.scheduled.clone().map_or(Value::Null, Value::String),
            ],
            None => Vec::new(),
        }
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_WORK_UNAVAILABLE",
        "The Legal work rows are unavailable.",
    )
}

fn bounded_text(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 512 && !value.chars().any(char::is_control)
}

const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// One Legal record work row (WP transport shape).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalWorkRow {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub state: String,
    pub owner_id: String,
    pub updated_at: i64,
    pub purchase_can_act: Option<bool>,
}

impl LegalWorkRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        if bounded_text(&self.id)
            && bounded_text(&self.title)
            && bounded_text(&self.kind)
            && bounded_text(&self.state)
            && bounded_text(&self.owner_id)
            && (0..=MAX_SAFE).contains(&self.updated_at)
        {
            Ok(())
        } else {
            Err(unavailable())
        }
    }
}

/// One per-category assigned Legal task row (WP transport shape).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalAssignedTaskWorkRow {
    pub id: String,
    pub item_id: String,
    pub title: String,
    pub record_title: String,
    pub state: String,
    pub updated_at: i64,
    pub purchase_can_act: Option<bool>,
}

impl LegalAssignedTaskWorkRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        if bounded_text(&self.id)
            && bounded_text(&self.item_id)
            && bounded_text(&self.title)
            && bounded_text(&self.record_title)
            && bounded_text(&self.state)
            && (0..=MAX_SAFE).contains(&self.updated_at)
        {
            Ok(())
        } else {
            Err(unavailable())
        }
    }
}

/// One Legal approval work row (WP transport shape).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalApprovalWorkRow {
    pub id: String,
    pub title: String,
    pub updated_at: i64,
    pub purchase_can_act: Option<bool>,
}

impl LegalApprovalWorkRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        if bounded_text(&self.id)
            && bounded_text(&self.title)
            && (0..=MAX_SAFE).contains(&self.updated_at)
        {
            Ok(())
        } else {
            Err(unavailable())
        }
    }
}

/// One bound `legalWork` fan-out read: records, per-category assigned
/// tasks, then pending approvals, already visibility-scoped by the
/// owner reads. `purchase_can_act` stays `None` until the enforced
/// filter stage ([`filter_legal_work_rows`]) applies facts.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LegalWorkRows {
    pub records: Vec<LegalWorkRow>,
    pub tasks: Vec<LegalAssignedTaskWorkRow>,
    pub approvals: Vec<LegalApprovalWorkRow>,
}

/// Retained `filterLegalPurchasedWork` rewrite stage over the
/// transport bundle. `None` facts (disabled/shadow enforcement, or
/// no legal items) leave the bundle untouched. Otherwise rows whose
/// WP item id (`<id>`, `legal-task:<id>`, `legal-approval:<id>`) is
/// absent from `facts` drop, and kept rows carry
/// `purchase_can_act = Some(fact)` for the WP mapper's redaction.
pub fn filter_legal_work_rows(
    bundle: LegalWorkRows,
    facts: Option<&BTreeMap<String, bool>>,
) -> LegalWorkRows {
    let Some(facts) = facts else {
        return bundle;
    };
    let LegalWorkRows {
        records,
        tasks,
        approvals,
    } = bundle;
    LegalWorkRows {
        records: records
            .into_iter()
            .filter_map(|mut row| {
                row.purchase_can_act = Some(*facts.get(&row.id)?);
                Some(row)
            })
            .collect(),
        tasks: tasks
            .into_iter()
            .filter_map(|mut row| {
                row.purchase_can_act = Some(*facts.get(&format!("legal-task:{}", row.id))?);
                Some(row)
            })
            .collect(),
        approvals: approvals
            .into_iter()
            .filter_map(|mut row| {
                row.purchase_can_act = Some(*facts.get(&format!("legal-approval:{}", row.id))?);
                Some(row)
            })
            .collect(),
    }
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Retained `visibility(actor)` binds: `[company, branch, branch,
/// department, department, user]` plus the requester created-by
/// bind for `legal_requester` actors.
fn visibility_binds(actor: &LegalWorkActor) -> Vec<Value> {
    let branch = actor.branch_id.clone().map_or(Value::Null, Value::String);
    let department = actor
        .department_id
        .clone()
        .map_or(Value::Null, Value::String);
    let mut values = vec![
        Value::String(actor.company_id.clone()),
        branch.clone(),
        branch,
        department.clone(),
        department,
        Value::String(actor.user_id.clone()),
    ];
    if actor.is_requester() {
        values.push(Value::String(actor.user_id.clone()));
    }
    values
}

async fn fetch(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Vec<sqlx::postgres::PgRow>, Error> {
    let planned = plan_legal_read(kind, values).map_err(|_| Error::from(unavailable()))?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(numbered(&planned.sql)));
    for value in &planned.values {
        match value {
            Value::String(text) => query = query.bind(text.as_str()),
            Value::Null => query = query.bind(None::<&str>),
            Value::Number(number) => match number.as_i64() {
                Some(value) => query = query.bind(value),
                None => return Err(unavailable().into()),
            },
            other => {
                let _ = other;
                return Err(unavailable().into());
            }
        }
    }
    Ok(query.fetch_all(&mut *connection).await?)
}

fn vis(actor: &LegalWorkActor) -> &'static str {
    if actor.is_requester() { "r" } else { "n" }
}

/// Read the Legal work bundle for the actor on the caller's
/// connection (the caller owns the Holding transaction).
///
/// Binding contract for Work Projection: project the authorized
/// context onto [`LegalWorkActor`], resolve [`LegalWorkScope`] with
/// the retained dispatch (legal purchase scope + scheduled-feature
/// predicate + engineering context, exactly as
/// `integrationsKind`/task-kind selection in the retained adapter),
/// call this, then in enforced mode execute the
/// `legal_rd_work_rows_*` filter read on the same connection,
/// compute per-item can-act facts (kind capability settle/new-work
/// axes, `legal.documents`/`legal.obligations` settle gates,
/// `legal.edit`/`legal.approve` permissions — retained formula),
/// and finish with [`filter_legal_work_rows`]. No `legal.read`
/// returns an empty bundle without touching the database. Beta/
/// module applicability is decided by the caller (the Legal job is
/// never beta-skipped; production module `legal`).
pub async fn read_legal_work_rows(
    connection: &mut PgConnection,
    actor: &LegalWorkActor,
    scope: &LegalWorkScope,
    now: i64,
) -> Result<LegalWorkRows, Error> {
    if !actor.can_read() {
        return Ok(LegalWorkRows::default());
    }
    if actor.user_id.is_empty() || actor.company_id.is_empty() {
        return Err(BusinessError::invalid(
            "LEGAL_WORK_ACTOR_INVALID",
            "Use one bounded Legal work context.",
        )
        .into());
    }
    let visibility = visibility_binds(actor);
    let suffix = scope.variant.suffix();
    let extra = scope.extra();

    let records_kind = format!("legal_rd_integrations_records_{}_{}", vis(actor), suffix);
    let mut record_binds = visibility.clone();
    record_binds.extend([
        Value::String(actor.user_id.clone()),
        Value::String(actor.user_id.clone()),
        Value::Number(now.into()),
        Value::String(actor.user_id.clone()),
    ]);
    record_binds.extend(extra.iter().cloned());
    let mut records = Vec::new();
    for row in fetch(connection, &records_kind, &record_binds).await? {
        let mapped = LegalWorkRow {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            kind: row.try_get("kind")?,
            state: row.try_get("state")?,
            owner_id: row.try_get("owner_id")?,
            updated_at: row.try_get("updated_at")?,
            purchase_can_act: None,
        };
        mapped.validate_source()?;
        records.push(mapped);
    }

    let mut tasks = Vec::new();
    for category in LEGAL_TASK_CATEGORIES {
        let kind = format!(
            "legal_rd_integrations_tasks_{category}_{}_{}",
            vis(actor),
            suffix
        );
        let mut binds = visibility.clone();
        binds.push(Value::String(actor.user_id.clone()));
        binds.extend(extra.iter().cloned());
        for row in fetch(connection, &kind, &binds).await? {
            let mapped = LegalAssignedTaskWorkRow {
                id: row.try_get("id")?,
                item_id: row.try_get("item_id")?,
                title: row.try_get("title")?,
                record_title: row.try_get("record_title")?,
                state: row.try_get("state")?,
                updated_at: row.try_get("updated_at")?,
                purchase_can_act: None,
            };
            mapped.validate_source()?;
            tasks.push(mapped);
        }
    }

    let approvals_kind = format!("legal_rd_integrations_approvals_{}_{}", vis(actor), suffix);
    let mut approval_binds = visibility.clone();
    approval_binds.push(Value::String(actor.user_id.clone()));
    approval_binds.extend(extra.iter().cloned());
    let mut approvals = Vec::new();
    for row in fetch(connection, &approvals_kind, &approval_binds).await? {
        let mapped = LegalApprovalWorkRow {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            updated_at: row.try_get("updated_at")?,
            purchase_can_act: None,
        };
        mapped.validate_source()?;
        approvals.push(mapped);
    }

    Ok(LegalWorkRows {
        records,
        tasks,
        approvals,
    })
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_plan::{
        LEGAL_RD_INTEGRATIONS_RECORDS_N_MGR, LEGAL_RD_INTEGRATIONS_RECORDS_N_OPEN,
        LEGAL_RD_INTEGRATIONS_RECORDS_R_ENG, legal_read_plan_bind_count,
    };

    fn actor(role: &str, permissions: &[&str]) -> LegalWorkActor {
        LegalWorkActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            role: role.into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn record(id: &str) -> LegalWorkRow {
        LegalWorkRow {
            id: id.into(),
            title: "Service agreement".into(),
            kind: "contract".into(),
            state: "draft".into(),
            owner_id: "owner".into(),
            updated_at: 100,
            purchase_can_act: None,
        }
    }

    #[test]
    fn visibility_binds_follow_the_retained_shape() {
        let plain = actor("legal_manager", &["legal.read"]);
        assert_eq!(
            visibility_binds(&plain),
            [
                Value::String("company".into()),
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
                Value::String("owner".into()),
            ]
        );
        let requester = actor("legal_requester", &["legal.read"]);
        assert_eq!(visibility_binds(&requester).len(), 7);
        assert_eq!(
            visibility_binds(&requester)[6],
            Value::String("owner".into())
        );
    }

    #[test]
    fn every_variant_kind_resolves_in_the_registry() {
        for variant in [
            LegalWorkVariant::Open,
            LegalWorkVariant::Enforced,
            LegalWorkVariant::Manager,
            LegalWorkVariant::EnforcedProd,
            LegalWorkVariant::ManagerProd,
            LegalWorkVariant::EngEnforced,
            LegalWorkVariant::EngManager,
        ] {
            for vis in ["n", "r"] {
                for family in ["records", "approvals"] {
                    let kind = format!("legal_rd_integrations_{family}_{vis}_{}", variant.suffix());
                    assert!(
                        legal_read_plan_bind_count(&kind).is_some(),
                        "missing plan {kind}"
                    );
                }
                for category in LEGAL_TASK_CATEGORIES {
                    let kind = format!(
                        "legal_rd_integrations_tasks_{category}_{vis}_{}",
                        variant.suffix()
                    );
                    assert!(
                        legal_read_plan_bind_count(&kind).is_some(),
                        "missing plan {kind}"
                    );
                }
            }
        }
        assert_eq!(
            LEGAL_RD_INTEGRATIONS_RECORDS_N_OPEN,
            "legal_rd_integrations_records_n_open"
        );
        assert_eq!(
            LEGAL_RD_INTEGRATIONS_RECORDS_N_MGR,
            "legal_rd_integrations_records_n_mgr"
        );
        assert_eq!(
            LEGAL_RD_INTEGRATIONS_RECORDS_R_ENG,
            "legal_rd_integrations_records_r_eng"
        );
    }

    #[test]
    fn filter_stage_drops_absent_sets_facts_and_passes_none_through() {
        let bundle = LegalWorkRows {
            records: vec![record("rec-1"), record("rec-2")],
            tasks: vec![LegalAssignedTaskWorkRow {
                id: "task-1".into(),
                item_id: "rec-1".into(),
                title: "Call".into(),
                record_title: "Service agreement".into(),
                state: "pending".into(),
                updated_at: 90,
                purchase_can_act: None,
            }],
            approvals: vec![LegalApprovalWorkRow {
                id: "rec-2".into(),
                title: "Service agreement".into(),
                updated_at: 80,
                purchase_can_act: None,
            }],
        };
        assert_eq!(filter_legal_work_rows(bundle.clone(), None), bundle);

        let facts: BTreeMap<String, bool> = BTreeMap::from([
            ("rec-1".to_owned(), true),
            ("legal-task:task-1".to_owned(), false),
            // rec-2 record absent: drops as a record, but its approval
            // twin survives under the approval key.
            ("legal-approval:rec-2".to_owned(), true),
        ]);
        let kept = filter_legal_work_rows(bundle, Some(&facts));
        assert_eq!(kept.records.len(), 1);
        assert_eq!(kept.records[0].id, "rec-1");
        assert_eq!(kept.records[0].purchase_can_act, Some(true));
        assert_eq!(kept.tasks.len(), 1);
        assert_eq!(kept.tasks[0].purchase_can_act, Some(false));
        assert_eq!(kept.approvals.len(), 1);
        assert_eq!(kept.approvals[0].purchase_can_act, Some(true));
    }

    #[test]
    fn source_validation_rejects_malformed_rows() {
        assert!(record("rec-1").validate_source().is_ok());
        assert!(
            LegalWorkRow {
                updated_at: -1,
                ..record("rec-1")
            }
            .validate_source()
            .is_err()
        );
        assert!(
            LegalApprovalWorkRow {
                title: String::new(),
                id: "x".into(),
                updated_at: 1,
                purchase_can_act: None,
            }
            .validate_source()
            .is_err()
        );
    }

    // -- DB-gated leased-Postgres coverage -------------------------------

    use super::fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('company','company','main-company','Company',NULL,'company',NULL,'active',1),\
             ('branch','branch','one','Branch One','company','company','branch','active',1),\
             ('dept','department','two','Dept Two','branch','company','branch','active',1);\
             INSERT INTO legal_items(id,company_id,branch_id,department_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,due_date,owner_id,created_by,state,version,created_at,updated_at) VALUES \
             ('rec-own','company','branch','dept','contract','Own agreement','Own description','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'owner','owner','draft',1,0,300),\
             ('rec-other','company','branch','dept','matter','Other agreement','Other description','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'other','other','in_review',1,0,200),\
             ('rec-closed','company','branch','dept','contract','Closed agreement','Closed description','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'owner','owner','completed',1,0,100);\
             INSERT INTO legal_case_events(id,item_id,category,title,owner_id,due_date,state,version,data,created_by,updated_by,updated_at) VALUES \
             ('evt-1','rec-own','hearing','File response','owner','2026-12-01','planned',1,'{}','owner','owner',300),\
             ('evt-done','rec-own','hearing','Done step','owner',NULL,'completed',1,'{}','owner','owner',100);\
             INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,version,created_at,updated_at) VALUES \
             ('inst-1','company','branch','dept','legal','rec-other','request',1,'other','approver','pending',0,1,0,0);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,approver_pool_json,required_role,stage,route_snapshot_json) VALUES \
             ('step-1','inst-1',0,'approver','named','pending','[]',NULL,'department_approval','{}')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn db_actor(user: &str, permissions: &[&str]) -> LegalWorkActor {
        LegalWorkActor {
            user_id: user.into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            role: "legal_manager".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    #[tokio::test]
    async fn legal_work_rows_scope_sources_and_filter_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let owner = db_actor("owner", &["legal.read", "legal.edit"]);

            // Open variant: own records (incl. closed state filtered by
            // plan), own case-event task, no approvals for owner.
            let bundle = read_legal_work_rows(
                &mut transaction,
                &owner,
                &LegalWorkScope::open(),
                1_800_000_000_000,
            )
            .await
            .unwrap();
            let record_ids: Vec<&str> = bundle.records.iter().map(|row| row.id.as_str()).collect();
            assert!(record_ids.contains(&"rec-own"));
            // The records read is owner/created/signer-scoped.
            assert!(!record_ids.contains(&"rec-other"));
            assert!(!record_ids.contains(&"rec-closed"));
            assert!(
                bundle
                    .records
                    .iter()
                    .all(|row| row.purchase_can_act.is_none())
            );
            let own = bundle
                .records
                .iter()
                .find(|row| row.id == "rec-own")
                .unwrap();
            assert_eq!(own.title, "Own agreement");
            assert_eq!(own.owner_id, "owner");
            assert_eq!(bundle.tasks.len(), 1);
            assert_eq!(bundle.tasks[0].id, "evt-1");
            assert_eq!(bundle.tasks[0].item_id, "rec-own");
            assert_eq!(bundle.tasks[0].record_title, "Own agreement");
            assert!(bundle.approvals.is_empty());

            // Approver sees the pending approval for rec-other.
            let approver = db_actor("approver", &["legal.read", "legal.approve"]);
            let bundle = read_legal_work_rows(
                &mut transaction,
                &approver,
                &LegalWorkScope::open(),
                1_800_000_000_000,
            )
            .await
            .unwrap();
            assert_eq!(bundle.approvals.len(), 1);
            assert_eq!(bundle.approvals[0].id, "rec-other");

            // No legal.read: empty bundle without reading.
            let denied = db_actor("owner", &["legal.edit"]);
            let bundle = read_legal_work_rows(
                &mut transaction,
                &denied,
                &LegalWorkScope::open(),
                1_800_000_000_000,
            )
            .await
            .unwrap();
            assert_eq!(bundle, LegalWorkRows::default());

            // Enforced filter stage over the DB rows: granted record
            // and task keep facts, absent approval drops.
            let owner = db_actor("owner", &["legal.read", "legal.edit"]);
            let bundle = read_legal_work_rows(
                &mut transaction,
                &owner,
                &LegalWorkScope::open(),
                1_800_000_000_000,
            )
            .await
            .unwrap();
            let facts: BTreeMap<String, bool> = BTreeMap::from([
                ("rec-own".to_owned(), true),
                ("legal-task:evt-1".to_owned(), false),
            ]);
            let kept = filter_legal_work_rows(bundle, Some(&facts));
            assert_eq!(kept.records.len(), 1);
            assert_eq!(kept.records[0].purchase_can_act, Some(true));
            assert_eq!(kept.tasks.len(), 1);
            assert_eq!(kept.tasks[0].purchase_can_act, Some(false));
            assert!(kept.approvals.is_empty());

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[test]
    fn bounded_text_counts_unicode_scalars() {
        assert!(bounded_text(&"\u{00e9}".repeat(512)));
        assert!(!bounded_text(&"\u{00e9}".repeat(513)));
    }
}
