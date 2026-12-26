//! Owner-local [`FollowupWorkspaceBackend`] for the r3 follow-up workspace.
//!
//! Composition supplies only the registered Holding pool per target
//! ([`router_for_holdings`]); this backend owns the whole read in one
//! retained SERIALIZABLE transaction on that pool: bounded context headers,
//! the current-assignment authority re-check, the per-kind Commercial
//! purchase admission and the workspace statements, in the retained
//! TypeScript gate order (`followupPurchasedAccess` then `workspace`).
//! Permissions are always re-derived from current assignments inside the
//! transaction; the transported permissions header never mints authority.

use super::application::{WorkspaceFuture, WorkspaceInput, render_workspace};
use super::domain::{WorkspaceQuery, request_invalid};
use super::http::{
    AuthorizedFollowupWorkspace, FollowupWorkspaceBackend, FollowupWorkspaceTarget,
    WORKSPACE_BRANCH, WORKSPACE_CONTEXT_ASSIGNMENT, WORKSPACE_CONTEXT_COMPANY,
    WORKSPACE_CONTEXT_PERMISSIONS, WORKSPACE_CONTEXT_USER, WORKSPACE_DEPARTMENT, router,
};
use super::postgres::read_workspace_on_connection;
use erpx_commercial_server::public::capability_decision::{
    PgCapabilityDecisionReader, PurchasedAccess,
};
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

type Error = PgTransactionError<BusinessError>;

const QUOTE_CAPABILITY: &str = "sales.quotes";
const SALES_CAPABILITY: &str = "sales.orders";

const SOURCE_SQL: &str = "SELECT o.branch_id,o.department_id,o.kind FROM commerce_orders o \
 JOIN finance_parties p ON p.id=o.party_id AND p.company_id=o.company_id AND p.kind='customer' \
 WHERE o.id=$1 AND o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$3) \
 AND ($4::text IS NULL OR o.department_id=$4) AND o.kind IN ('quote','sales')";

const ASSIGNMENT_USER_SQL: &str = "SELECT user_id,company_id FROM assignments WHERE id=$1";

const AUTHORITY_SQL: &str = "SELECT EXISTS(SELECT 1 FROM assignments g \
 WHERE g.user_id=$1 AND g.company_id=$2 \
 AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_role_allows(g.role,g.company_id,$3) \
 AND (g.scope_kind='holding' OR (g.scope_kind='branch' AND g.scope_node_id=$4) \
 OR (g.scope_kind='department' AND g.scope_node_id=$5)))";

/// Exact registered Holding target for [`router_for_holdings`].
pub struct FollowupWorkspacePoolTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_FOLLOWUP_WORKSPACE_UNAVAILABLE",
        "The native customer follow-up workspace read is unavailable.",
    )
}

fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FOLLOWUP_ACCESS_CHANGED",
        "The original customer follow-up assignment is no longer current.",
    )
}

fn source_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CUSTOMER_FOLLOWUP_SOURCE_NOT_FOUND",
        "The actual customer quotation or Sales source is unavailable in this workspace.",
    )
}

fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "The actual quotation or Sales package history is required.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => unavailable(),
    }
}

/// Same environment selection as the composition follow-up backend.
fn mode_from_env() -> PackageEnforcementMode {
    match std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
        .unwrap_or_else(|_| "disabled".to_owned())
        .as_str()
    {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        _ => PackageEnforcementMode::Enforced,
    }
}

fn now() -> TimestampMillis {
    TimestampMillis::new(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or(0),
    )
}

fn bounded_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

#[derive(Clone, Debug)]
struct WorkspaceContext {
    company_id: String,
    user_id: String,
    assignment_id: Option<String>,
    branch_id: Option<String>,
    department_id: Option<String>,
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

/// Transported context only. The permissions header may be present but is
/// deliberately not read for authority decisions.
fn parse_context(headers: &HeaderMap) -> Result<WorkspaceContext, BusinessError> {
    let company_id = unique_header(headers, WORKSPACE_CONTEXT_COMPANY)?
        .filter(|value| bounded_id(value))
        .ok_or_else(request_invalid)?
        .to_owned();
    let user_id = match unique_header(headers, WORKSPACE_CONTEXT_USER)? {
        Some(value) if bounded_id(value) => value.to_owned(),
        Some(_) => return Err(request_invalid()),
        None => String::new(),
    };
    let assignment_id = unique_header(headers, WORKSPACE_CONTEXT_ASSIGNMENT)?
        .map(|value| {
            bounded_id(value)
                .then(|| value.to_owned())
                .ok_or_else(request_invalid)
        })
        .transpose()?;
    unique_header(headers, WORKSPACE_CONTEXT_PERMISSIONS)?;
    let branch_id = unique_header(headers, WORKSPACE_BRANCH)?
        .map(|value| {
            bounded_id(value)
                .then(|| value.to_owned())
                .ok_or_else(request_invalid)
        })
        .transpose()?;
    let department_id = unique_header(headers, WORKSPACE_DEPARTMENT)?
        .map(|value| {
            bounded_id(value)
                .then(|| value.to_owned())
                .ok_or_else(request_invalid)
        })
        .transpose()?;
    Ok(WorkspaceContext {
        company_id,
        user_id,
        assignment_id,
        branch_id,
        department_id,
    })
}

fn resolve_user_id(
    company_id: &str,
    user_id: Option<&str>,
    found: Option<(&str, &str)>,
) -> Result<String, BusinessError> {
    if let Some(user_id) = user_id {
        return Ok(user_id.to_owned());
    }
    match found {
        Some((user_id, found_company)) if found_company == company_id => Ok(user_id.to_owned()),
        Some(_) => Err(request_invalid()),
        None => Err(access_changed()),
    }
}

async fn current_assignment(
    connection: &mut PgConnection,
    context: &WorkspaceContext,
    permission: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(AUTHORITY_SQL)
        .bind(&context.user_id)
        .bind(&context.company_id)
        .bind(permission)
        .bind(branch_id)
        .bind(department_id)
        .fetch_one(&mut *connection)
        .await?)
}

/// Retained `followupPurchasedAccess` aggregate over the selected
/// capabilities, in the requested capability order.
fn aggregate_purchase(
    capabilities: &[&str],
    accesses: &BTreeMap<String, PurchasedAccess>,
) -> Result<Value, BusinessError> {
    let mut new_work = false;
    let mut settle_existing = false;
    let mut history = false;
    let mut revisions = Vec::with_capacity(capabilities.len());
    for capability in capabilities {
        let access = accesses.get(*capability).ok_or_else(unavailable)?;
        new_work |= access.new_work;
        settle_existing |= access.settle_existing;
        history |= access.history;
        revisions.push(access.revision.clone());
    }
    Ok(json!({
        "newWork": new_work,
        "settleExisting": settle_existing,
        "history": history,
        "revision": revisions.join(":"),
    }))
}

async fn execute(
    connection: &mut PgConnection,
    context: &WorkspaceContext,
    query: &WorkspaceQuery,
    mode: PackageEnforcementMode,
) -> Result<AuthorizedFollowupWorkspace, Error> {
    let mut owned = context.clone();
    if owned.user_id.is_empty() {
        let assignment_id = owned
            .assignment_id
            .clone()
            .ok_or_else(request_invalid)?;
        let found = match sqlx::query(ASSIGNMENT_USER_SQL)
            .bind(&assignment_id)
            .fetch_optional(&mut *connection)
            .await?
        {
            Some(row) => Some((
                row.try_get::<String, _>("user_id")?,
                row.try_get::<String, _>("company_id")?,
            )),
            None => None,
        };
        owned.user_id = resolve_user_id(
            &owned.company_id,
            None,
            found
                .as_ref()
                .map(|(user_id, company_id)| (user_id.as_str(), company_id.as_str())),
        )?;
    }
    let context = &owned;
    let selected_id = query.order_id.as_deref().filter(|value| !value.is_empty());
    let mut purchase: Option<Value> = None;
    let mut quote_history = true;
    let mut sales_history = true;
    if mode == PackageEnforcementMode::Disabled {
        if !current_assignment(
            connection,
            context,
            "commerce.read",
            context.branch_id.as_deref(),
            context.department_id.as_deref(),
        )
        .await?
        {
            return Err(access_changed().into());
        }
    } else {
        let mut kind: Option<String> = None;
        let mut source_branch: Option<String> = None;
        let mut source_department: Option<String> = None;
        if let Some(order_id) = selected_id {
            let row = sqlx::query(SOURCE_SQL)
                .bind(order_id)
                .bind(&context.company_id)
                .bind(context.branch_id.as_deref())
                .bind(context.department_id.as_deref())
                .fetch_optional(&mut *connection)
                .await?
                .ok_or_else(source_not_found)?;
            source_branch = row.try_get("branch_id")?;
            source_department = row.try_get("department_id")?;
            kind = Some(row.try_get::<String, _>("kind")?);
        }
        let authority_branch = source_branch.as_deref().or(context.branch_id.as_deref());
        let authority_department = source_department
            .as_deref()
            .or(context.department_id.as_deref());
        if !current_assignment(
            connection,
            context,
            "commerce.read",
            authority_branch,
            authority_department,
        )
        .await?
        {
            return Err(access_changed().into());
        }
        let catalogue = current_package_catalogue()?;
        let company = CompanyId::new(context.company_id.clone()).map_err(|_| request_invalid())?;
        let mut reader = PgCapabilityDecisionReader::new(company, connection, &catalogue);
        let capabilities: Vec<String> =
            vec![QUOTE_CAPABILITY.to_owned(), SALES_CAPABILITY.to_owned()];
        let accesses = reader.accesses(&capabilities, mode, now()).await?;
        quote_history = accesses
            .get(QUOTE_CAPABILITY)
            .map(|access| access.history)
            .ok_or_else(unavailable)?;
        sales_history = accesses
            .get(SALES_CAPABILITY)
            .map(|access| access.history)
            .ok_or_else(unavailable)?;
        let selected_capabilities: &[&str] = match kind.as_deref() {
            Some("quote") => &[QUOTE_CAPABILITY],
            Some("sales") => &[SALES_CAPABILITY],
            _ => &[QUOTE_CAPABILITY, SALES_CAPABILITY],
        };
        let aggregated = aggregate_purchase(selected_capabilities, &accesses)?;
        if selected_id.is_some()
            && !aggregated
                .get("history")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            return Err(package_required().into());
        }
        purchase = Some(aggregated);
    }
    let can_sell = current_assignment(
        connection,
        context,
        "commerce.sales",
        context.branch_id.as_deref(),
        context.department_id.as_deref(),
    )
    .await?;
    let can_manage = current_assignment(
        connection,
        context,
        "commerce.approve",
        context.branch_id.as_deref(),
        context.department_id.as_deref(),
    )
    .await?;
    let input = WorkspaceInput {
        company_id: &context.company_id,
        branch_id: context.branch_id.as_deref(),
        department_id: context.department_id.as_deref(),
        order_id: query.order_id.as_deref(),
        user_id: &context.user_id,
        can_read: true,
        can_sell,
        can_manage,
        quote_history,
        sales_history,
    };
    let rows = read_workspace_on_connection(connection, input).await?;
    Ok(AuthorizedFollowupWorkspace {
        data: render_workspace(rows, input),
        purchase,
    })
}

/// Owner-local backend over one Holding pool. `new` derives the package
/// enforcement mode from the environment; `with_mode` binds it explicitly.
pub struct PgFollowupWorkspaceBackend {
    pool: Option<DatabasePool>,
    mode: PackageEnforcementMode,
}

impl PgFollowupWorkspaceBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self::with_mode(pool, mode_from_env())
    }

    pub fn with_mode(pool: DatabasePool, mode: PackageEnforcementMode) -> Self {
        Self {
            pool: Some(pool),
            mode,
        }
    }

    /// No pool: context validation still runs, then the read fails closed.
    pub fn fail_closed() -> Self {
        Self {
            pool: None,
            mode: PackageEnforcementMode::Enforced,
        }
    }

    /// Router target constructor for the existing `router` mount.
    pub fn into_target(
        self: Arc<Self>,
        host: impl Into<String>,
        holding_slug: impl Into<String>,
        origin: impl Into<String>,
    ) -> FollowupWorkspaceTarget {
        FollowupWorkspaceTarget {
            host: host.into(),
            holding_slug: holding_slug.into(),
            origin: origin.into(),
            backend: self,
        }
    }
}

impl FollowupWorkspaceBackend for PgFollowupWorkspaceBackend {
    fn read<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
        query: &'a WorkspaceQuery,
    ) -> WorkspaceFuture<'a, AuthorizedFollowupWorkspace> {
        Box::pin(async move {
            query.validate()?;
            let context = parse_context(headers)?;
            let pool = self.pool.clone().ok_or_else(unavailable)?;
            let mode = self.mode;
            let owned_query = WorkspaceQuery {
                order_id: query.order_id.clone(),
            };
            PgUnitOfWork::new(pool)
                .run_once(TransactionOptions::default(), move |connection| {
                    Box::pin(async move { execute(connection, &context, &owned_query, mode).await })
                })
                .await
                .map_err(business)
        })
    }
}

/// Composition-facing constructor: one owner-local backend per registered
/// Holding pool, mirroring the lane-30 mount shape.
pub fn router_for_holdings(
    targets: Vec<(FollowupWorkspacePoolTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    router(
        targets
            .into_iter()
            .map(|(target, pool)| FollowupWorkspaceTarget {
                host: target.host,
                holding_slug: target.holding_slug,
                origin: target.origin,
                backend: Arc::new(PgFollowupWorkspaceBackend::new(pool)),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_commercial_server::public::capability_decision::PurchasedAccessCodes;
    use erpx_commercial_server::public::purchases::PackageDecisionCode;

    fn access(new_work: bool, history: bool, revision: &str) -> PurchasedAccess {
        PurchasedAccess {
            new_work,
            settle_existing: false,
            history,
            revision: revision.to_owned(),
            codes: PurchasedAccessCodes {
                new_work: PackageDecisionCode::Granted,
                settle_existing: PackageDecisionCode::Granted,
                history: PackageDecisionCode::Granted,
            },
        }
    }

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(*name, value.parse().unwrap());
        }
        map
    }

    #[test]
    fn aggregate_purchase_matches_retained_shape_and_order() {
        let mut accesses = BTreeMap::new();
        accesses.insert(QUOTE_CAPABILITY.to_owned(), access(true, false, "rq"));
        accesses.insert(SALES_CAPABILITY.to_owned(), access(false, true, "rs"));
        let both = aggregate_purchase(&[QUOTE_CAPABILITY, SALES_CAPABILITY], &accesses).unwrap();
        assert_eq!(
            both,
            json!({"newWork":true,"settleExisting":false,"history":true,"revision":"rq:rs"})
        );
        let quote_only = aggregate_purchase(&[QUOTE_CAPABILITY], &accesses).unwrap();
        assert_eq!(quote_only["history"], false);
        assert_eq!(quote_only["revision"], "rq");
        assert!(aggregate_purchase(&["missing"], &accesses).is_err());
    }

    #[tokio::test]
    async fn context_headers_are_required_bounded_and_unique() {
        let backend = PgFollowupWorkspaceBackend::fail_closed();
        let query = WorkspaceQuery::default();
        let missing = backend
            .read(
                "h",
                "acme",
                &headers(&[("x-erpx-workspace-branch", "branch")]),
                &query,
            )
            .await
            .unwrap_err();
        assert_eq!(missing.code, "CUSTOMER_FOLLOWUP_REQUEST_INVALID");
        let duplicate = backend
            .read(
                "h",
                "acme",
                &headers(&[
                    ("x-erpx-context-company", "company"),
                    ("x-erpx-context-company", "company"),
                    ("x-erpx-context-user", "owner"),
                ]),
                &query,
            )
            .await
            .unwrap_err();
        assert_eq!(duplicate.code, "CUSTOMER_FOLLOWUP_REQUEST_INVALID");
        let valid = headers(&[
            ("x-erpx-context-company", "company"),
            ("x-erpx-context-user", "owner"),
            ("x-erpx-context-permissions", "commerce.read,commerce.sales"),
        ]);
        // Forged/valid transported permissions never mint authority: with no
        // pool the read still fails closed instead of trusting the header.
        let unbound = backend.read("h", "acme", &valid, &query).await.unwrap_err();
        assert_eq!(unbound.code, "CUSTOMER_FOLLOWUP_WORKSPACE_UNAVAILABLE");
    }

    #[test]
    fn user_resolves_from_assignment_row_when_header_absent() {
        assert_eq!(
            resolve_user_id("company", Some("owner"), None).unwrap(),
            "owner"
        );
        assert_eq!(
            resolve_user_id("company", None, Some(("owner", "company"))).unwrap(),
            "owner"
        );
        assert_eq!(
            resolve_user_id("company", None, Some(("owner", "other")))
                .unwrap_err()
                .code,
            "CUSTOMER_FOLLOWUP_REQUEST_INVALID"
        );
        assert_eq!(
            resolve_user_id("company", None, None).unwrap_err().code,
            "FOLLOWUP_ACCESS_CHANGED"
        );
        let parsed = parse_context(&headers(&[
            ("x-erpx-context-company", "company"),
            ("x-erpx-context-assignment", "assignment-owner"),
        ]))
        .unwrap();
        assert!(parsed.user_id.is_empty());
        assert_eq!(parsed.assignment_id.as_deref(), Some("assignment-owner"));
        let unbound = parse_context(&headers(&[
            ("x-erpx-context-company", "company"),
            ("x-erpx-context-user", "../owner"),
        ]));
        assert!(unbound.is_err());
    }

    #[tokio::test]
    async fn pool_backend_authority_and_purchase_gates_on_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        use crate::adapters::followup_work_db_fixture;
        use erpx_platform_runtime_server::public::postgres::{
            MigrationTrack, load_migrations, migrate_database,
        };
        followup_work_db_fixture::with_database(4, |pool| async move {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../migrations/postgres");
            let files = load_migrations(root, MigrationTrack::HoldingWrite)
                .await
                .unwrap();
            migrate_database(&pool, MigrationTrack::HoldingWrite, &files)
                .await
                .unwrap();
            sqlx::raw_sql(
                "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) \
                 VALUES('company','company','company','Company',NULL,'company',NULL,'active',1),\
                 ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) \
                 VALUES('company','owner','local:owner','active','local',1)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,scope_kind,scope_node_id,source) \
                 VALUES('assignment-owner','owner','sales_manager','[]','company','branch',0,9000000000000,NULL,'holding',NULL,'manual')",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            sqlx::raw_sql(
                "INSERT INTO hr_people(id,company_id,user_id,legal_name,country_code,status,version,created_by,created_at,updated_at,merged_into_id) \
                 VALUES('person-owner','company','owner','Person owner','TH','active',1,'fixture',1,1,NULL); \
                 INSERT INTO hr_engagements(id,company_id,person_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) \
                 VALUES('engagement-owner','company','person-owner','employee','salaried','active','2020-01-01',NULL,'Sales','THB',1,'fixture',1,1); \
                 INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at) \
                 VALUES('party-1','company','customer','C1','Customer','THB',30,0,'active',1,1,1); \
                 INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) \
                 VALUES('warehouse-1','company','branch','WH1','Main warehouse','active',1); \
                 INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,version,created_by,approved_by,created_at,updated_at) \
                 VALUES('order-1','company','branch',NULL,'quote','Q-1','party-1','warehouse-1','THB','2026-09-02','2026-09-03','','confirmed',1000,0,NULL,3,'owner','owner',100,300); \
                 INSERT INTO customer_followups(id,company_id,order_id,owner_id,due_date,next_action,status,version,created_by,created_at,updated_at) \
                 VALUES('quote-followup','company','order-1','owner','2026-10-01','Call','open',1,'owner',1,1)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let owner_headers = headers(&[
                ("x-erpx-context-company", "company"),
                ("x-erpx-context-user", "owner"),
                ("x-erpx-workspace-branch", "branch"),
                ("x-erpx-context-permissions", "commerce.read,commerce.sales"),
            ]);
            let disabled = PgFollowupWorkspaceBackend::with_mode(
                pool.clone(),
                PackageEnforcementMode::Disabled,
            );
            let read = disabled
                .read("acme.example.test", "acme", &owner_headers, &WorkspaceQuery::default())
                .await
                .unwrap();
            assert!(read.purchase.is_none());
            assert_eq!(read.data["items"][0]["id"], "quote-followup");
            assert_eq!(read.data["userId"], "owner");
            let ghost = headers(&[
                ("x-erpx-context-company", "company"),
                ("x-erpx-context-user", "ghost"),
                ("x-erpx-workspace-branch", "branch"),
            ]);
            let denied = disabled
                .read("acme.example.test", "acme", &ghost, &WorkspaceQuery::default())
                .await
                .unwrap_err();
            assert_eq!(denied.code, "FOLLOWUP_ACCESS_CHANGED");
            let enforced = PgFollowupWorkspaceBackend::with_mode(
                pool.clone(),
                PackageEnforcementMode::Enforced,
            );
            let selected = WorkspaceQuery {
                order_id: Some("order-1".into()),
            };
            let gated = enforced
                .read("acme.example.test", "acme", &owner_headers, &selected)
                .await
                .unwrap_err();
            assert_eq!(gated.code, "PACKAGE_REQUIRED");
            let missing_query = WorkspaceQuery {
                order_id: Some("missing-order".into()),
            };
            let missing = enforced
                .read("acme.example.test", "acme", &owner_headers, &missing_query)
                .await
                .unwrap_err();
            assert_eq!(missing.code, "CUSTOMER_FOLLOWUP_SOURCE_NOT_FOUND");
            let unselected = enforced
                .read("acme.example.test", "acme", &owner_headers, &WorkspaceQuery::default())
                .await
                .unwrap();
            assert_eq!(unselected.purchase.unwrap()["history"], false);
            assert_eq!(unselected.data["items"], json!([]));
            let assignment_headers = headers(&[
                ("x-erpx-context-company", "company"),
                ("x-erpx-context-assignment", "assignment-owner"),
                ("x-erpx-workspace-branch", "branch"),
            ]);
            let derived = disabled
                .read(
                    "acme.example.test",
                    "acme",
                    &assignment_headers,
                    &WorkspaceQuery::default(),
                )
                .await
                .unwrap();
            assert_eq!(derived.data["userId"], "owner");
            assert_eq!(derived.data["items"][0]["id"], "quote-followup");
            let wrong_company = headers(&[
                ("x-erpx-context-company", "other-company"),
                ("x-erpx-context-assignment", "assignment-owner"),
            ]);
            let mismatched = disabled
                .read(
                    "acme.example.test",
                    "acme",
                    &wrong_company,
                    &WorkspaceQuery::default(),
                )
                .await
                .unwrap_err();
            assert_eq!(mismatched.code, "CUSTOMER_FOLLOWUP_REQUEST_INVALID");
            let unknown_assignment = headers(&[
                ("x-erpx-context-company", "company"),
                ("x-erpx-context-assignment", "assignment-ghost"),
            ]);
            let stale = disabled
                .read(
                    "acme.example.test",
                    "acme",
                    &unknown_assignment,
                    &WorkspaceQuery::default(),
                )
                .await
                .unwrap_err();
            assert_eq!(stale.code, "FOLLOWUP_ACCESS_CHANGED");
        })
        .await;
    }

    #[test]
    fn targets_queue_for_the_existing_router() {
        let backend = Arc::new(PgFollowupWorkspaceBackend::fail_closed());
        let target = backend.into_target("acme.example.test", "acme", "https://acme.example.test");
        assert!(router(vec![target]).is_ok());
    }
}
