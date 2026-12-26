//! Owner-local [`MarketingBackend`] for the native Marketing read.
//!
//! Composition supplies only the registered Holding pool per target
//! ([`router_for_holdings`]); this backend owns the whole read in one
//! SERIALIZABLE transaction on that pool: bounded context headers, the
//! current-assignment authority re-check (records permission + Marketing
//! module member), the `sales.marketing` purchase admission (plus
//! `finance.accounting` history and the CRM handoff controls on their
//! branches) and the workspace/detail statements, in the retained
//! TypeScript gate order (`requireMarketingPurchasedRead`, then the
//! application read, then the envelope merges). Permissions are always
//! re-derived from current assignments inside the transaction; the
//! transported permissions header never mints authority.

use super::application::{MarketingFuture, MarketingInput, render_detail, render_workspace};
use super::domain::{MarketingQuery, request_invalid};
use super::http::{
    MARKETING_BRANCH, MARKETING_CONTEXT_COMPANY, MARKETING_CONTEXT_PERMISSIONS,
    MARKETING_CONTEXT_USER, MARKETING_DEPARTMENT, MarketingBackend, MarketingTarget, router,
};
use super::postgres::{
    candidate_source_exists_on_connection, read_detail_on_connection, read_workspace_on_connection,
};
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
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

type Error = PgTransactionError<BusinessError>;

const MARKETING_CAPABILITY: &str = "sales.marketing";
const FINANCE_CAPABILITY: &str = "finance.accounting";
const CRM_CAPABILITY: &str = "sales.crm";

const AUTHORITY_SQL: &str = "SELECT EXISTS(SELECT 1 FROM assignments g \
WHERE g.user_id=$1 AND g.company_id=$2 \
AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
AND iam_role_allows(g.role,g.company_id,$3) \
AND (g.scope_kind='holding' OR (g.scope_kind='branch' AND g.scope_node_id=$4) \
OR (g.scope_kind='department' AND g.scope_node_id=$5)))";

const MODULE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM assignments g \
WHERE g.user_id=$1 AND g.company_id=$2 \
AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
AND (jsonb_array_length(g.modules_json::jsonb)=0 OR g.modules_json::jsonb @> jsonb_build_array('marketing'::text)))";

/// Exact registered Holding target for [`router_for_holdings`].
pub struct MarketingPoolTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_READ_UNAVAILABLE",
        "The native Marketing read is unavailable.",
    )
}

fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MARKETING_ACCESS_CHANGED",
        "The original Marketing assignment is no longer current.",
    )
}

fn source_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MARKETING_SOURCE_NOT_FOUND",
        "The original Marketing source is unavailable in this workspace.",
    )
}

fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "The Marketing addon or retained history is required.",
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

/// Mirrors `attachmentsV2Readable()` in the retained Files owner.
fn publications_readable_from_env() -> bool {
    std::env::var("ERPX_ATTACHMENTS_V2").as_deref() == Ok("true")
        || std::env::var("ERPX_ATTACHMENTS_READ_ONLY").as_deref() == Ok("true")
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
struct MarketingContext {
    company_id: String,
    user_id: String,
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
fn parse_context(headers: &HeaderMap) -> Result<MarketingContext, BusinessError> {
    let company_id = unique_header(headers, MARKETING_CONTEXT_COMPANY)?
        .filter(|value| bounded_id(value))
        .ok_or_else(request_invalid)?
        .to_owned();
    let user_id = unique_header(headers, MARKETING_CONTEXT_USER)?
        .filter(|value| bounded_id(value))
        .ok_or_else(request_invalid)?
        .to_owned();
    unique_header(headers, MARKETING_CONTEXT_PERMISSIONS)?;
    let branch_id = unique_header(headers, MARKETING_BRANCH)?
        .map(|value| {
            bounded_id(value)
                .then(|| value.to_owned())
                .ok_or_else(request_invalid)
        })
        .transpose()?;
    let department_id = unique_header(headers, MARKETING_DEPARTMENT)?
        .map(|value| {
            bounded_id(value)
                .then(|| value.to_owned())
                .ok_or_else(request_invalid)
        })
        .transpose()?;
    Ok(MarketingContext {
        company_id,
        user_id,
        branch_id,
        department_id,
    })
}

async fn current_assignment(
    connection: &mut PgConnection,
    context: &MarketingContext,
    permission: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(AUTHORITY_SQL)
        .bind(&context.user_id)
        .bind(&context.company_id)
        .bind(permission)
        .bind(context.branch_id.as_deref())
        .bind(context.department_id.as_deref())
        .fetch_one(&mut *connection)
        .await?)
}

async fn module_member(
    connection: &mut PgConnection,
    context: &MarketingContext,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(MODULE_SQL)
        .bind(&context.user_id)
        .bind(&context.company_id)
        .fetch_one(&mut *connection)
        .await?)
}

/// Retained purchase aggregate over the selected capabilities, in the
/// requested capability order (`{newWork,settleExisting,history,revision}`).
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
    context: &MarketingContext,
    query: &MarketingQuery,
    mode: PackageEnforcementMode,
    publications_readable: bool,
) -> Result<Value, Error> {
    let candidate_id = match query {
        MarketingQuery::Workspace => None,
        MarketingQuery::Detail(id) => Some(id.as_str()),
    };
    let enforced = mode != PackageEnforcementMode::Disabled;
    // Retained gate order: current authority first (records.read + module),
    // then the guarded detail source probe, then purchase history.
    if !module_member(connection, context).await?
        || !current_assignment(connection, context, "records.read").await?
    {
        return Err(access_changed().into());
    }
    let can_write = current_assignment(connection, context, "records.write").await?;
    let finance_read = current_assignment(connection, context, "finance.read").await?;

    let mut purchase: Option<Value> = None;
    let mut cost_history = true;
    let mut handoff_sales = false;
    let mut handoff_purchase: Option<Value> = None;
    if enforced {
        let catalogue = current_package_catalogue()?;
        let company = CompanyId::new(context.company_id.clone()).map_err(|_| request_invalid())?;
        let is_detail = candidate_id.is_some();
        if let Some(id) = candidate_id {
            let probe_input = MarketingInput {
                company_id: &context.company_id,
                branch_id: context.branch_id.as_deref(),
                department_id: context.department_id.as_deref(),
                user_id: &context.user_id,
                candidate_id: Some(id),
                enforced,
                can_link_cost: false,
                finance_history: false,
                publications_readable: false,
            };
            if !candidate_source_exists_on_connection(connection, probe_input, id).await? {
                return Err(source_not_found().into());
            }
        }
        let mut reader = PgCapabilityDecisionReader::new(company, connection, &catalogue);
        let mut capabilities: Vec<String> = vec![MARKETING_CAPABILITY.to_owned()];
        if is_detail {
            capabilities.push(CRM_CAPABILITY.to_owned());
        } else if finance_read {
            capabilities.push(FINANCE_CAPABILITY.to_owned());
        }
        let accesses = reader.accesses(&capabilities, mode, now()).await?;
        let marketing = accesses.get(MARKETING_CAPABILITY).ok_or_else(unavailable)?;
        if !marketing.history {
            return Err(package_required().into());
        }
        purchase = Some(aggregate_purchase(&[MARKETING_CAPABILITY], &accesses)?);
        if is_detail {
            let crm = accesses.get(CRM_CAPABILITY).ok_or_else(unavailable)?;
            handoff_sales = current_assignment(connection, context, "commerce.read").await?
                && current_assignment(connection, context, "commerce.sales").await?;
            handoff_purchase = Some(json!({
                "newWork": crm.new_work && marketing.new_work,
                "settleExisting": crm.settle_existing && marketing.settle_existing,
                "history": crm.history && marketing.history,
                "revision": crm.revision,
            }));
        } else {
            cost_history = if finance_read {
                accesses
                    .get(FINANCE_CAPABILITY)
                    .map(|access| access.history)
                    .ok_or_else(unavailable)?
            } else {
                false
            };
        }
    }

    let input = MarketingInput {
        company_id: &context.company_id,
        branch_id: context.branch_id.as_deref(),
        department_id: context.department_id.as_deref(),
        user_id: &context.user_id,
        candidate_id,
        enforced,
        can_link_cost: finance_read && can_write,
        finance_history: cost_history,
        publications_readable,
    };
    let mut data = match query {
        MarketingQuery::Workspace => {
            let rows = read_workspace_on_connection(connection, input).await?;
            render_workspace(rows, input)?
        }
        MarketingQuery::Detail(id) => {
            let rows = read_detail_on_connection(connection, input, id).await?;
            render_detail(rows)?
        }
    };
    if let Some(envelope) = purchase {
        let object = data.as_object_mut().ok_or_else(unavailable)?;
        object.insert("purchase".into(), envelope);
        object.insert("canWrite".into(), json!(can_write));
        match query {
            MarketingQuery::Workspace => {
                object.insert("costHistory".into(), json!(cost_history));
            }
            MarketingQuery::Detail(_) => {
                let created_by = object
                    .get("candidate")
                    .and_then(|candidate| candidate.get("created_by"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let can_handoff = handoff_sales && can_write && created_by != context.user_id;
                object.insert("canHandoff".into(), json!(can_handoff));
                if let Some(handoff) = handoff_purchase {
                    object.insert("handoffPurchase".into(), handoff);
                }
            }
        }
    }
    Ok(data)
}

/// Owner-local backend over one Holding pool. `new` derives the package
/// enforcement mode and the attachments-read gate from the environment;
/// `with_mode` binds the mode explicitly.
pub struct PgMarketingBackend {
    pool: Option<DatabasePool>,
    mode: PackageEnforcementMode,
    publications_readable: bool,
}

impl PgMarketingBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self::with_mode(pool, mode_from_env())
    }

    pub fn with_mode(pool: DatabasePool, mode: PackageEnforcementMode) -> Self {
        Self {
            pool: Some(pool),
            mode,
            publications_readable: publications_readable_from_env(),
        }
    }

    /// No pool: context validation still runs, then the read fails closed.
    pub fn fail_closed() -> Self {
        Self {
            pool: None,
            mode: PackageEnforcementMode::Enforced,
            publications_readable: false,
        }
    }

    /// Router target constructor for the existing `router` mount.
    pub fn into_target(
        self: Arc<Self>,
        host: impl Into<String>,
        holding_slug: impl Into<String>,
        origin: impl Into<String>,
    ) -> MarketingTarget {
        MarketingTarget {
            host: host.into(),
            holding_slug: holding_slug.into(),
            origin: origin.into(),
            backend: self,
        }
    }
}

impl MarketingBackend for PgMarketingBackend {
    fn read<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
        query: &'a MarketingQuery,
    ) -> MarketingFuture<'a, Value> {
        Box::pin(async move {
            let context = parse_context(headers)?;
            let pool = self.pool.clone().ok_or_else(unavailable)?;
            let mode = self.mode;
            let publications_readable = self.publications_readable;
            let owned_query = query.clone();
            PgUnitOfWork::new(pool)
                .run_once(TransactionOptions::default(), move |connection| {
                    Box::pin(async move {
                        execute(
                            connection,
                            &context,
                            &owned_query,
                            mode,
                            publications_readable,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }
}

/// Composition-facing constructor: one owner-local backend per registered
/// Holding pool, mirroring the lane-30 mount shape.
pub fn router_for_holdings(
    targets: Vec<(MarketingPoolTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    router(
        targets
            .into_iter()
            .map(|(target, pool)| MarketingTarget {
                host: target.host,
                holding_slug: target.holding_slug,
                origin: target.origin,
                backend: Arc::new(PgMarketingBackend::new(pool)),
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
    fn aggregate_purchase_matches_retained_shape() {
        let mut accesses = BTreeMap::new();
        accesses.insert(MARKETING_CAPABILITY.to_owned(), access(true, true, "rm"));
        let both = aggregate_purchase(&[MARKETING_CAPABILITY], &accesses).unwrap();
        assert_eq!(
            both,
            json!({"newWork":true,"settleExisting":false,"history":true,"revision":"rm"})
        );
        assert!(aggregate_purchase(&["missing"], &accesses).is_err());
    }

    #[tokio::test]
    async fn context_headers_are_required_bounded_and_unique() {
        let backend = PgMarketingBackend::fail_closed();
        let query = MarketingQuery::Workspace;
        let missing = backend
            .read(
                "h",
                "acme",
                &headers(&[("x-erpx-workspace-branch", "branch")]),
                &query,
            )
            .await
            .unwrap_err();
        assert_eq!(missing.code, "MARKETING_REQUEST_INVALID");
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
        assert_eq!(duplicate.code, "MARKETING_REQUEST_INVALID");
        // Valid context reaches the unbound pool and fails closed there.
        let unbound = backend
            .read(
                "h",
                "acme",
                &headers(&[
                    ("x-erpx-context-company", "company"),
                    ("x-erpx-context-user", "owner"),
                ]),
                &query,
            )
            .await
            .unwrap_err();
        assert_eq!(unbound.code, "MARKETING_READ_UNAVAILABLE");
    }
}
