//! Owner-local [`FollowupDetailBackend`] for the r3 follow-up detail.
//!
//! Composition supplies only the registered Holding pool per target
//! ([`router_for_holdings`]); this backend owns the whole read in one
//! retained SERIALIZABLE transaction on that pool: bounded context headers,
//! the current-assignment authority re-check, the per-kind Commercial
//! purchase admission and the detail statements, in the retained
//! TypeScript gate order (`followupPurchasedAccess` then `detail`).
//! Permissions are always re-derived from current assignments inside the
//! transaction; the transported permissions header never mints authority.

use super::application::{DetailFuture, DetailInput, render_detail};
use super::domain::request_invalid;
use super::http::{
    AuthorizedFollowupDetail, DETAIL_BRANCH, DETAIL_CONTEXT_ASSIGNMENT, DETAIL_CONTEXT_COMPANY,
    DETAIL_CONTEXT_PERMISSIONS, DETAIL_CONTEXT_USER, DETAIL_DEPARTMENT, FollowupDetailBackend,
    FollowupDetailTarget, router,
};
use super::postgres::read_detail_on_connection;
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

const ASSIGNMENT_USER_SQL: &str = "SELECT user_id,company_id FROM assignments WHERE id=$1";

const SOURCE_SQL: &str = "SELECT o.branch_id,o.department_id,o.kind FROM customer_followups c \
 JOIN commerce_orders o ON o.id=c.order_id AND o.company_id=c.company_id \
 JOIN finance_parties p ON p.id=o.party_id AND p.company_id=o.company_id AND p.kind='customer' \
 WHERE c.id=$1 AND o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$3) \
 AND ($4::text IS NULL OR o.department_id=$4) AND o.kind IN ('quote','sales')";

const AUTHORITY_SQL: &str = "SELECT EXISTS(SELECT 1 FROM assignments g \
 WHERE g.user_id=$1 AND g.company_id=$2 \
 AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_role_allows(g.role,g.company_id,$3) \
 AND (g.scope_kind='holding' OR (g.scope_kind='branch' AND g.scope_node_id=$4) \
 OR (g.scope_kind='department' AND g.scope_node_id=$5)))";

/// Exact registered Holding target for [`router_for_holdings`].
pub struct FollowupDetailPoolTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_FOLLOWUP_DETAIL_UNAVAILABLE",
        "The native customer follow-up detail read is unavailable.",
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
struct DetailContext {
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
fn parse_context(headers: &HeaderMap) -> Result<DetailContext, BusinessError> {
    let company_id = unique_header(headers, DETAIL_CONTEXT_COMPANY)?
        .filter(|value| bounded_id(value))
        .ok_or_else(request_invalid)?
        .to_owned();
    let user_id = match unique_header(headers, DETAIL_CONTEXT_USER)? {
        Some(value) if bounded_id(value) => value.to_owned(),
        Some(_) => return Err(request_invalid()),
        None => String::new(),
    };
    let assignment_id = unique_header(headers, DETAIL_CONTEXT_ASSIGNMENT)?
        .map(|value| {
            bounded_id(value)
                .then(|| value.to_owned())
                .ok_or_else(request_invalid)
        })
        .transpose()?;
    unique_header(headers, DETAIL_CONTEXT_PERMISSIONS)?;
    let branch_id = unique_header(headers, DETAIL_BRANCH)?
        .map(|value| {
            bounded_id(value)
                .then(|| value.to_owned())
                .ok_or_else(request_invalid)
        })
        .transpose()?;
    let department_id = unique_header(headers, DETAIL_DEPARTMENT)?
        .map(|value| {
            bounded_id(value)
                .then(|| value.to_owned())
                .ok_or_else(request_invalid)
        })
        .transpose()?;
    Ok(DetailContext {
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
    context: &DetailContext,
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
    context: &DetailContext,
    followup_id: &str,
    mode: PackageEnforcementMode,
) -> Result<AuthorizedFollowupDetail, Error> {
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
        let row = sqlx::query(SOURCE_SQL)
            .bind(followup_id)
            .bind(&context.company_id)
            .bind(context.branch_id.as_deref())
            .bind(context.department_id.as_deref())
            .fetch_optional(&mut *connection)
            .await?
            .ok_or_else(source_not_found)?;
        let source_branch: Option<String> = row.try_get("branch_id")?;
        let source_department: Option<String> = row.try_get("department_id")?;
        let kind: String = row.try_get("kind")?;
        if !current_assignment(
            connection,
            context,
            "commerce.read",
            source_branch.as_deref(),
            source_department.as_deref(),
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
        let selected_capabilities: &[&str] = match kind.as_str() {
            "quote" => &[QUOTE_CAPABILITY],
            _ => &[SALES_CAPABILITY],
        };
        let aggregated = aggregate_purchase(selected_capabilities, &accesses)?;
        if !aggregated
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
    let input = DetailInput {
        company_id: &context.company_id,
        branch_id: context.branch_id.as_deref(),
        department_id: context.department_id.as_deref(),
        followup_id,
        user_id: &context.user_id,
        can_read: true,
        can_sell,
        can_manage,
        quote_history,
        sales_history,
    };
    let rows = read_detail_on_connection(connection, input).await?;
    Ok(AuthorizedFollowupDetail {
        data: render_detail(rows, input).map_err(Error::from)?,
        purchase,
    })
}

/// Owner-local backend over one Holding pool. `new` derives the package
/// enforcement mode from the environment; `with_mode` binds it explicitly.
pub struct PgFollowupDetailBackend {
    pool: Option<DatabasePool>,
    mode: PackageEnforcementMode,
}

impl PgFollowupDetailBackend {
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
    ) -> FollowupDetailTarget {
        FollowupDetailTarget {
            host: host.into(),
            holding_slug: holding_slug.into(),
            origin: origin.into(),
            backend: self,
        }
    }
}

impl FollowupDetailBackend for PgFollowupDetailBackend {
    fn read<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
        followup_id: &'a str,
    ) -> DetailFuture<'a, AuthorizedFollowupDetail> {
        Box::pin(async move {
            if !bounded_id(followup_id) {
                return Err(request_invalid());
            }
            let context = parse_context(headers)?;
            let pool = self.pool.clone().ok_or_else(unavailable)?;
            let mode = self.mode;
            let owned_id = followup_id.to_owned();
            PgUnitOfWork::new(pool)
                .run_once(TransactionOptions::default(), move |connection| {
                    Box::pin(async move { execute(connection, &context, &owned_id, mode).await })
                })
                .await
                .map_err(business)
        })
    }
}

/// Composition-facing constructor: one owner-local backend per registered
/// Holding pool, mirroring the workspace mount shape.
pub fn router_for_holdings(
    targets: Vec<(FollowupDetailPoolTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    router(
        targets
            .into_iter()
            .map(|(target, pool)| FollowupDetailTarget {
                host: target.host,
                holding_slug: target.holding_slug,
                origin: target.origin,
                backend: Arc::new(PgFollowupDetailBackend::new(pool)),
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
        let backend = PgFollowupDetailBackend::fail_closed();
        let missing = backend
            .read(
                "h",
                "acme",
                &headers(&[("x-erpx-workspace-branch", "branch")]),
                "f-1",
            )
            .await
            .unwrap_err();
        assert_eq!(missing.code, "CUSTOMER_FOLLOWUP_REQUEST_INVALID");
        let invalid = backend
            .read(
                "h",
                "acme",
                &headers(&[
                    ("x-erpx-context-company", "company"),
                    ("x-erpx-context-user", "owner"),
                ]),
                "a/b",
            )
            .await
            .unwrap_err();
        assert_eq!(invalid.code, "CUSTOMER_FOLLOWUP_REQUEST_INVALID");
        let unbound = backend
            .read(
                "h",
                "acme",
                &headers(&[
                    ("x-erpx-context-company", "company"),
                    ("x-erpx-context-user", "owner"),
                ]),
                "f-1",
            )
            .await
            .unwrap_err();
        assert_eq!(unbound.code, "CUSTOMER_FOLLOWUP_DETAIL_UNAVAILABLE");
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
    }
}
