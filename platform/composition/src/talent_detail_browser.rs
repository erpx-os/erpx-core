use crate::http_scope::BusinessScopeSlugs;
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use sqlx::PgConnection;
use std::{collections::BTreeMap, sync::Arc};

const INTERNAL_HEADERS: [&str; 6] = [
    "x-erpx-context-actor",
    "x-erpx-context-company",
    "x-erpx-context-branch",
    "x-erpx-context-department",
    "x-erpx-talent-documents",
    "x-erpx-talent-write",
];

#[derive(Clone)]
pub struct TalentDetailBrowserTarget {
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
}

struct TalentDetailBrowserState {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: BTreeMap<(String, String), TalentDetailBrowserTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TalentDetailFacts {
    actor: String,
    company: String,
    branch: Option<String>,
    department: Option<String>,
    can_manage_documents: bool,
    can_write: bool,
}

#[derive(Clone, Copy)]
struct TalentDetailSources;

impl HoldingWorkSourcePreparation for TalentDetailSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "TALENT_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_TALENT_DETAIL_UNAVAILABLE",
        "The native Talent detail read is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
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

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn detail_slug(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 9
        || parts[0] != ""
        || parts[1] != "api"
        || parts[2] != "v1"
        || parts[3] != "holdings"
        || parts[5] != "talent"
        || parts[6] != "applications"
        || parts[8] != "detail"
        || parts[4].is_empty()
        || parts[7].is_empty()
    {
        return None;
    }
    Some(parts[4].to_owned())
}

fn unique_host(headers: &HeaderMap) -> Option<String> {
    let mut values = headers.get_all("host").iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first
        .to_str()
        .ok()
        .filter(|host| !host.is_empty())
        .map(str::to_owned)
}

fn remove_internal_headers(headers: &mut HeaderMap) {
    for name in INTERNAL_HEADERS {
        headers.remove(name);
    }
}

fn stamp_header(
    headers: &mut HeaderMap,
    name: HeaderName,
    value: &str,
) -> Result<(), BusinessError> {
    let value = HeaderValue::from_str(value).map_err(|_| unavailable())?;
    headers.insert(name, value);
    Ok(())
}

fn stamp_facts(headers: &mut HeaderMap, facts: &TalentDetailFacts) -> Result<(), BusinessError> {
    stamp_header(
        headers,
        HeaderName::from_static("x-erpx-context-company"),
        &facts.company,
    )?;
    stamp_header(
        headers,
        HeaderName::from_static("x-erpx-context-actor"),
        &facts.actor,
    )?;
    if let Some(branch) = &facts.branch {
        stamp_header(
            headers,
            HeaderName::from_static("x-erpx-context-branch"),
            branch,
        )?;
    }
    if let Some(department) = &facts.department {
        stamp_header(
            headers,
            HeaderName::from_static("x-erpx-context-department"),
            department,
        )?;
    }
    stamp_header(
        headers,
        HeaderName::from_static("x-erpx-talent-documents"),
        if facts.can_manage_documents { "1" } else { "0" },
    )?;
    stamp_header(
        headers,
        HeaderName::from_static("x-erpx-talent-write"),
        if facts.can_write { "1" } else { "0" },
    )
}

async fn authorize(
    state: &TalentDetailBrowserState,
    target: &TalentDetailBrowserTarget,
    host: &str,
    headers: &HeaderMap,
) -> Result<TalentDetailFacts, BusinessError> {
    let inbound = parse_inbound_account_request(&state.policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(not_found());
    }
    let (branch, department) = state.scopes.slugs(headers)?;
    let company_raw = unique_request_header(headers, "x-erpx-context-company")?
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .ok_or_else(scope)?;
    let company = CompanyId::new(company_raw)?;
    let captured = headers.clone();
    let input_company = company.clone();
    let input_branch = branch.clone();
    let input_department = department.clone();
    let holding = target.holding.clone();
    let authorized_company = company.clone();
    target
        .authorizer
        .execute_with_sources_deferred(
            host,
            inbound.into_proof(),
            move || {
                if unique_request_header(&captured, "x-erpx-context-company")?
                    .is_some_and(|value| value != input_company.as_str())
                {
                    return Err(scope());
                }
                Ok(HoldingWorkspaceRequest {
                    company_id: input_company.clone(),
                    branch_slug: input_branch.clone(),
                    department_slug: input_department.clone(),
                    expected: None,
                    mutation: false,
                })
            },
            WorkAuthorizationRequest {
                permission: "records.read".into(),
                module: Some("talent".into()),
                destination: "talent".into(),
                api: true,
            },
            TalentDetailSources,
            move |_connection, current| {
                let holding = holding.clone();
                let company = authorized_company.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(scope().into());
                    }
                    current.require_permission("records.read")?;
                    current.require_permission("records.review")?;
                    let workspace = current.selection().workspace();
                    Ok(TalentDetailFacts {
                        actor: current.user_id().as_str().to_owned(),
                        company: workspace.company_id.as_str().to_owned(),
                        branch: workspace
                            .branch_id
                            .as_ref()
                            .map(|value| value.as_str().to_owned()),
                        department: workspace
                            .department_id
                            .as_ref()
                            .map(|value| value.as_str().to_owned()),
                        can_manage_documents: current.has_permission("talent.documents.manage"),
                        can_write: current.has_permission("records.write"),
                    })
                })
            },
        )
        .await
        .map_err(business)
}

async fn translate(
    State(state): State<Arc<TalentDetailBrowserState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(slug) = detail_slug(request.uri().path()) else {
        return next.run(request).await;
    };
    let Some(host) = unique_host(request.headers()) else {
        return next.run(request).await;
    };
    let Some(target) = state.targets.get(&(host.clone(), slug)).cloned() else {
        return next.run(request).await;
    };
    let headers = request.headers().clone();
    remove_internal_headers(request.headers_mut());
    match authorize(&state, &target, &host, &headers).await {
        Ok(facts) => match stamp_facts(request.headers_mut(), &facts) {
            Ok(()) => next.run(request).await,
            Err(error) => error_response(error),
        },
        Err(error) => error_response(error),
    }
}

pub fn talent_detail_browser_layer(
    router: Router,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<(String, String, TalentDetailBrowserTarget)>,
) -> Router {
    let state = Arc::new(TalentDetailBrowserState {
        policy,
        scopes,
        targets: targets
            .into_iter()
            .map(|(host, slug, target)| ((host, slug), target))
            .collect(),
    });
    router.layer(middleware::from_fn_with_state(state, translate))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request as HttpRequest,
        routing::get,
    };
    use tower::ServiceExt;

    fn forged() -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-actor", "forged-user"),
            ("x-erpx-context-company", "forged-company"),
            ("x-erpx-context-branch", "forged-branch"),
            ("x-erpx-context-department", "forged-department"),
            ("x-erpx-talent-documents", "1"),
            ("x-erpx-talent-write", "1"),
        ] {
            headers.insert(name, HeaderValue::from_static(value));
        }
        headers
    }

    fn facts() -> TalentDetailFacts {
        TalentDetailFacts {
            actor: "user-1".into(),
            company: "company-1".into(),
            branch: Some("branch-1".into()),
            department: None,
            can_manage_documents: true,
            can_write: false,
        }
    }

    #[test]
    fn slug_parses_only_the_exact_detail_path() {
        assert_eq!(
            detail_slug("/api/v1/holdings/acme/talent/applications/app-1/detail"),
            Some("acme".to_owned())
        );
        assert_eq!(
            detail_slug("/api/v1/holdings/acme/talent/applications/app-1"),
            None
        );
        assert_eq!(
            detail_slug("/api/v1/holdings//talent/applications/app-1/detail"),
            None
        );
        assert_eq!(
            detail_slug("/api/v1/holdings/acme/talent/applications//detail"),
            None
        );
        assert_eq!(detail_slug("/api/v1/holdings/acme/talent/workspace"), None);
        assert_eq!(
            detail_slug("/api/v1/holdings/acme/talent/applications/app-1/detail/x"),
            None
        );
    }

    #[test]
    fn stamp_replaces_every_forged_internal_header() {
        let mut headers = forged();
        remove_internal_headers(&mut headers);
        stamp_facts(&mut headers, &facts()).unwrap();
        let get = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
        assert_eq!(get("x-erpx-context-actor"), Some("user-1"));
        assert_eq!(get("x-erpx-context-company"), Some("company-1"));
        assert_eq!(get("x-erpx-context-branch"), Some("branch-1"));
        assert_eq!(get("x-erpx-context-department"), None);
        assert_eq!(get("x-erpx-talent-documents"), Some("1"));
        assert_eq!(get("x-erpx-talent-write"), Some("0"));
    }

    #[test]
    fn removal_alone_clears_every_forged_internal_header() {
        let mut headers = forged();
        remove_internal_headers(&mut headers);
        for name in INTERNAL_HEADERS {
            assert_eq!(headers.get(name), None, "{name}");
        }
    }

    #[tokio::test]
    async fn error_response_keeps_owner_envelope_and_status_mapping() {
        let invalid = error_response(BusinessError::new(
            FailureKind::InvalidInput,
            "TALENT_DETAIL_INVALID",
            "Use a bounded Talent application detail read.",
        ));
        assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body = to_bytes(invalid.into_body(), 8192).await.unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(parsed["error"]["code"], "TALENT_DETAIL_INVALID");
        assert_eq!(
            parsed["error"]["message"],
            "Use a bounded Talent application detail read."
        );
        let denied = error_response(scope());
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn unknown_target_passes_through_to_the_owner_router() {
        let policy = Arc::new(AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: false,
            holdings: Vec::new(),
            products: Vec::new(),
        });
        let inner = Router::new().route(
            "/api/v1/holdings/{holding_slug}/talent/applications/{application_id}/detail",
            get(|| async { "inner" }),
        );
        let router = talent_detail_browser_layer(
            inner,
            policy,
            Arc::new(crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders),
            Vec::new(),
        );
        let response = router
            .oneshot(
                HttpRequest::builder()
                    .uri("/api/v1/holdings/acme/talent/applications/app-1/detail")
                    .header("host", "unknown.example.test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 8192).await.unwrap();
        assert_eq!(&body[..], b"inner");
    }
}
