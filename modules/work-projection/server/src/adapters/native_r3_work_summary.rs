//! Native owner route for `GET /api/v1/holdings/{holdingSlug}/work/summary`
//! (R3, lane L14).
//!
//! Exact retained behaviour of
//! `platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/work/
//! summary/route.ts`: `requireWorkContext` parity stays with composition
//! (its authorizer supplies the sealed `AuthorizedWorkContext` and the
//! Holding transaction); this module executes the summary read on that
//! transaction in Rust SQL — native snapshot facts with flow decoration
//! (`read_native_work_snapshot_with_domain_probe`), settled capability
//! probes (`active_staff_roster_required`, `covered_team`) with the
//! retained unavailable labels, the Expense purchase gate
//! (`expense_creation_available`), card preferences with the retained
//! degrade-on-any-failure catch, composition-supplied navigation
//! destinations — then assembles `getWorkSummary`, applies the
//! `paged=1` `projectWorkPage` branch, and returns
//! `canonicalDestinationLinks({data: work})` with
//! `Cache-Control: private, no-store`. Errors keep the retained
//! `errorResponse` envelope `{error:{code,message}}` with the status of
//! the business failure kind. `measureReadRequest` is diagnostics-only
//! in the retained route (development `ERPX_PERF_LOG=1` or the guarded
//! release cohort adds `X-ERPX-Read-Id`/`Server-Timing`); it changes no
//! payload and is not reproduced here.
//!
//! `/work/native-snapshot` is a different path covering only the
//! availability snapshot; this route additionally carries capabilities,
//! preferences, cards, `generatedAt`, `nextSteps` and the paged branch.

use crate::adapters::work_capability_probes::{
    ExpenseCreationProbe, InventoryPreparation, active_staff_roster_required, covered_team,
    expense_creation_available,
};
use crate::adapters::work_card_preferences::read_work_card_preferences;
use crate::adapters::work_snapshot_read::{
    DomainWorkProbe, read_native_work_snapshot_with_domain_probe,
};
use crate::adapters::work_summary_facts::{capability_scope, work_item_json};
use crate::domain::native_r3_work_summary::{
    FlowAttachRef, attach_flow_views, flow_attach_refs, paged_query, work_summary_capabilities,
    workspace_base,
};
use crate::domain::navigation_wire::canonical_envelope;
use crate::domain::work_capabilities::CapabilityProbe;
use crate::domain::work_summary::{
    WorkDestinationFact, WorkSummaryAssembly, assemble_work_summary, project_work_page,
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use erpx_workflow_server::public::commands::CommandActor;
use erpx_workflow_server::public::flow_work::work_flow_kind;
use serde_json::Value;
use sqlx::PgConnection;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

type Error = PgTransactionError<BusinessError>;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_SUMMARY_UNAVAILABLE",
        "The native Work summary is unavailable.",
    )
}

fn input() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Use the current Work route.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Composition-bound cross-owner ports, resolved on the caller's own
/// Holding connection. None of these mint authority: the sealed work
/// context arrives from the composition authorizer.
pub trait WorkSummaryPorts: Send + Sync {
    /// F3/F4 domain-owner snapshot sources; `None` keeps every applicable
    /// domain source an explicit unavailable label in the snapshot.
    fn domain_probe(&self) -> Option<&dyn DomainWorkProbe>;
    /// The purchased `people.expenses` new-work decision behind the
    /// Expense creation gate.
    fn expense_probe(&self) -> &dyn ExpenseCreationProbe;
    /// `canPrepareCounts`/`canPrepareTransfers` for the sealed actor:
    /// no department scope and the `inventory.prepare` grant.
    fn inventory(&self, current: &AuthorizedWorkContext) -> InventoryPreparation;
    /// The workflow command actor the card-preference SQL binds. Any
    /// refusal degrades preferences exactly like the retained catch.
    fn command_actor(
        &self,
        current: &AuthorizedWorkContext,
        now: i64,
    ) -> Result<CommandActor, BusinessError>;
    /// Full retained `FlowView` JSON per ref, aligned by index (`None`
    /// for a refused resolution). Bound to the Workflow combined flow
    /// resolver's per-item full-view read on this connection.
    fn flow_views<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        refs: &'a [FlowAttachRef],
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<Option<Value>>, BusinessError>;
    /// Visible navigation destinations in search order for the resolved
    /// workspace base; the summary assembly keeps the registered
    /// shortcut catalogue, exactly like `buildDestinationCards`.
    fn destinations<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        workspace_base: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<WorkDestinationFact>, BusinessError>;
}

/// Executes the retained summary read on the caller's Holding
/// transaction and returns the exact `{data: ...}` envelope after
/// `canonicalDestinationLinks`. Probe settlement mirrors
/// `Promise.allSettled`: a failed staff/team SQL read publishes its
/// unavailable label instead of failing the route, while the Expense
/// gate, snapshot persistence failures and destination refusals fail
/// the read (the retained route throws those to `errorResponse`).
/// Card preferences degrade on any failure, exactly like the retained
/// `.catch` arm, and are read last so a persistence refusal cannot
/// poison the SQL above.
pub async fn read_work_summary<P: WorkSummaryPorts + ?Sized>(
    ports: &P,
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    holding_slug: &str,
    query: Option<&str>,
    now: TimestampMillis,
) -> Result<Value, BusinessError> {
    let snapshot =
        read_native_work_snapshot_with_domain_probe(connection, current, now, ports.domain_probe())
            .await
            .map_err(business)?;
    let mut items: Vec<Value> = snapshot.items.iter().map(work_item_json).collect();
    let refs = flow_attach_refs(&snapshot.items, &work_flow_kind);
    if !refs.is_empty() {
        let views = ports.flow_views(connection, current, &refs, now).await.map_err(business)?;
        attach_flow_views(&mut items, &refs, &views);
    }
    let scope = capability_scope(current);
    let staff =
        match active_staff_roster_required(connection, scope.company_id, scope.user_id, now.get())
            .await
        {
            Ok(value) => CapabilityProbe::Value(value),
            Err(_) => CapabilityProbe::Unavailable,
        };
    let team = match covered_team(connection, &scope).await {
        Ok(value) => CapabilityProbe::Value(value),
        Err(_) => CapabilityProbe::Unavailable,
    };
    let expense_available =
        expense_creation_available(ports.expense_probe(), connection, scope.company_id, now)
            .await
            .map_err(business)?;
    let inventory = ports.inventory(current);
    let capabilities = work_summary_capabilities(
        current.beta(),
        staff,
        team,
        inventory.can_prepare_counts,
        inventory.can_prepare_transfers,
        expense_available,
    );
    let workspace = current.selection().workspace();
    let base = workspace_base(
        holding_slug,
        workspace.branch_slug.as_deref(),
        workspace.department_slug.as_deref(),
    );
    let destinations = ports.destinations(connection, current, &base, now).await.map_err(business)?;
    let preferences = match ports.command_actor(current, now.get()) {
        Ok(actor) => read_work_card_preferences(connection, &actor, now.get())
            .await
            .map_err(|_| ()),
        Err(_) => Err(()),
    };
    let summary = assemble_work_summary(WorkSummaryAssembly {
        workspace_base: base,
        items,
        unavailable_sources: snapshot
            .unavailable_sources
            .iter()
            .map(|label| (*label).to_owned())
            .collect(),
        capabilities,
        expense_allowed: expense_available,
        preferences,
        destinations,
        now: now.get(),
    });
    let data = match paged_query(query) {
        Some(page_query) => project_work_page(summary, &page_query),
        None => summary,
    };
    Ok(canonical_envelope(data))
}

// ---------------------------------------------------------------------------
// http ingress
// ---------------------------------------------------------------------------

pub type NativeWorkSummaryHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct NativeWorkSummaryHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: Option<&'a str>,
}

/// Composition backend: resolves the Account session and current work
/// authority (`requireWorkContext` parity), opens the Holding unit and
/// returns the exact envelope produced by [`read_work_summary`].
pub trait NativeWorkSummaryBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: NativeWorkSummaryHttpRequest<'a>,
    ) -> NativeWorkSummaryHttpFuture<'a, Value>;
}

pub struct NativeWorkSummaryHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn NativeWorkSummaryBackend>,
}

pub struct NativeWorkSummaryHttpState {
    targets: BTreeMap<(String, String), NativeWorkSummaryHttpTarget>,
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(input());
    }
    first
        .map(|value| value.to_str().map_err(|_| input()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    if !matches!(scheme, "https" | "http") || authority.is_empty() || authority.chars().count() > 255 {
        return false;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if host.is_empty()
        || host.chars().count() > 253
        || host.starts_with('.')
        || host.ends_with('.')
        || !host.split('.').all(|label| {
            !label.is_empty()
                && label.chars().count() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
    {
        return false;
    }
    match port {
        None => true,
        Some(port) => {
            !port.is_empty()
                && port.chars().count() <= 5
                && port.bytes().all(|byte| byte.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|value| value > 0)
        }
    }
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// The retained `errorResponse` envelope; `canonicalDestinationLinks`
/// is a no-op here because no error field name ends in `Href`/`_href`.
fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}

impl NativeWorkSummaryHttpState {
    pub fn new(targets: Vec<NativeWorkSummaryHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "WORK_SUMMARY_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<&'a NativeWorkSummaryHttpTarget, BusinessError> {
        let host = unique_header(headers, "host")?.ok_or_else(not_found)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(not_found)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(target)
    }

    pub async fn read(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self.read_inner(headers, holding_slug, query).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn read_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Result<Response, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        let envelope = target
            .backend
            .read(NativeWorkSummaryHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers,
                query,
            })
            .await?;
        let mut response = (StatusCode::OK, Json(envelope)).into_response();
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
        Ok(response)
    }
}

async fn read_handler(
    State(state): State<Arc<NativeWorkSummaryHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    state
        .read(request.headers(), &holding_slug, query.as_deref())
        .await
}

/// Build the native router over exact registered Holding targets. The
/// path keeps the retained `{holdingSlug}` segment name in the wire
/// contract; axum captures it as `holding_slug`.
pub fn native_work_summary_router(
    targets: Vec<NativeWorkSummaryHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(NativeWorkSummaryHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/work/summary",
            get(read_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        refuse: bool,
    }

    impl NativeWorkSummaryBackend for Fake {
        fn read<'a>(
            &'a self,
            request: NativeWorkSummaryHttpRequest<'a>,
        ) -> NativeWorkSummaryHttpFuture<'a, Value> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.query.unwrap_or("")
                ));
                if self.refuse {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "WORK_ROLE_REQUIRED",
                        "Choose a work role to continue.",
                    ));
                }
                Ok(json!({"data": {"items": []}}))
            })
        }
    }

    fn test_state(refuse: bool) -> (NativeWorkSummaryHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            refuse,
        });
        let state = NativeWorkSummaryHttpState::new(vec![NativeWorkSummaryHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        (state, fake)
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn headers(origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            "holding.erpxbrowser.test:3102".parse().unwrap(),
        );
        if let Some(origin) = origin {
            headers.insert(header::ORIGIN, origin.parse().unwrap());
        }
        headers
    }

    #[test]
    fn summary_success_keeps_cache_control_and_passes_query_through() {
        let (state, fake) = test_state(false);
        let response = block_on(state.read(
            &headers(Some("http://127.0.0.1:3102")),
            "acme",
            Some("paged=1&offset=30"),
        ));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["holding.erpxbrowser.test:3102:acme:paged=1&offset=30"]
        );
    }

    #[test]
    fn rejects_wrong_origin_unknown_holding_and_backend_refusal() {
        let (state, _) = test_state(false);
        assert_eq!(
            block_on(state.read(&headers(Some("https://evil.test")), "acme", None)).status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            block_on(state.read(&headers(Some("http://127.0.0.1:3102")), "other", None)).status(),
            StatusCode::NOT_FOUND
        );
        let (state, _) = test_state(true);
        assert_eq!(
            block_on(state.read(&headers(Some("http://127.0.0.1:3102")), "acme", None)).status(),
            StatusCode::FORBIDDEN
        );
    }

    #[test]
    fn router_rejects_duplicate_targets() {
        let backend: Arc<dyn NativeWorkSummaryBackend> = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            refuse: false,
        });
        let target = || NativeWorkSummaryHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: backend.clone(),
        };
        assert!(native_work_summary_router(vec![target()]).is_ok());
        assert!(native_work_summary_router(vec![target(), target()]).is_err());
    }
}
