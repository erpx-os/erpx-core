//! Owner-local axum ingress for the native handover-view GET read.
//!
//! Composition mounts this router on the private service. A request is
//! routed only to the facts/versions ports registered for its exact
//! `(Host, holding_slug)` pair, and the injected work context must agree
//! with that target's Company. The retained Next transport applies
//! `canonicalDestinationLinks` to the envelope; like the native Inbox
//! GETs, href canonicalization stays edge-owned and this handler returns
//! the exact `{data}` view with `Cache-Control: private, no-store`.

use crate::adapters::native_r3_handover_view::postgres::PgHandoverVersionsSource;
use crate::application::native_r3_handover_view::{
    HandoverActor, HandoverVersionsRead, HandoverViewFacts, HandoverViewHandler,
};
use crate::domain::native_r3_handover_view::HandoverView;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");

/// One exact registered Holding target. The Company is part of the target
/// so a caller cannot select another Company's handover by changing a
/// header.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ViewTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
}

pub type ViewConfiguredTarget = (
    ViewTarget,
    Arc<dyn HandoverViewFacts>,
    Arc<dyn HandoverVersionsRead>,
);

struct ViewState {
    company_id: String,
    handler: HandoverViewHandler,
}

struct ViewRouterState {
    targets: BTreeMap<(String, String), ViewState>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_HANDOVER_VIEW_INVALID",
        "Use one bounded handover read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_HANDOVER_VIEW_CONFIG_INVALID",
        "Use exact distinct registered Holding Company targets.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_')
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(invalid)
}

fn optional(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    Ok(unique_header(headers, name)?
        .filter(|value| !value.is_empty())
        .map(str::to_owned))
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

fn envelope(view: &HandoverView) -> serde_json::Value {
    serde_json::json!({"data": view})
}

fn bounded(body: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    response
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// One owner handler per Holding target; a request can only reach the
/// ports registered for its exact target. Composition supplies the facts
/// port (snapshot/plan/directory/PMS) and the versions port (owner-local
/// Postgres reader or a test probe).
pub fn configured(
    targets: Vec<ViewConfiguredTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, facts, versions) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || target.company_id.is_empty()
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    ViewState {
                        company_id: target.company_id,
                        handler: HandoverViewHandler::new(facts, versions),
                    },
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/handover",
            get(handover_view),
        )
        .with_state(Arc::new(ViewRouterState { targets: configured })))
}

async fn handover_view(
    State(state): State<Arc<ViewRouterState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let company = required(&headers, CONTEXT_COMPANY)?;
        let user = required(&headers, CONTEXT_USER)?;
        let branch = optional(&headers, CONTEXT_BRANCH)?;
        let department = optional(&headers, CONTEXT_DEPARTMENT)?;
        let host = unique_header(&headers, header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let target = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        if target.company_id != company {
            return Err(invalid());
        }
        let actor = HandoverActor {
            company_id: company,
            user_id: user,
            branch_id: branch,
            department_id: department,
        };
        let view = target.handler.read(actor, now_ms()).await?;
        Ok::<_, BusinessError>(envelope(&view))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

/// Pool-backed router: one owner versions reader per Holding pool plus the
/// composition facts port per target.
pub fn router_for_holdings(
    targets: Vec<(ViewTarget, DatabasePool, Arc<dyn HandoverViewFacts>)>,
) -> Result<Router, BusinessError> {
    let owners = targets
        .into_iter()
        .map(|(target, pool, facts)| {
            let versions: Arc<dyn HandoverVersionsRead> =
                Arc::new(PgHandoverVersionsSource::new(pool));
            (target, facts, versions)
        })
        .collect();
    configured(owners)
}

/// Single-pool router retained for owner tests and composition variants
/// that use one shared pool across registered targets.
pub fn router(
    pool: DatabasePool,
    targets: Vec<(ViewTarget, Arc<dyn HandoverViewFacts>)>,
) -> Result<Router, BusinessError> {
    router_for_holdings(
        targets
            .into_iter()
            .map(|(target, facts)| (target, pool.clone(), facts))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::native_r3_handover_view::ViewFuture;
    use crate::domain::native_r3_handover_view::{HandoverPerson, SnapshotItem};

    struct Facts;

    impl HandoverViewFacts for Facts {
        fn snapshot<'a>(
            &'a self,
            _actor: &'a HandoverActor,
            _now_ms: i64,
        ) -> ViewFuture<'a, (Vec<SnapshotItem>, Vec<String>)> {
            Box::pin(async move { Ok((Vec::new(), Vec::new())) })
        }

        fn planned_task_ids<'a>(
            &'a self,
            _actor: &'a HandoverActor,
            _date: &'a str,
            _snapshot: &'a [SnapshotItem],
        ) -> ViewFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn staff_people<'a>(
            &'a self,
            _actor: &'a HandoverActor,
        ) -> ViewFuture<'a, Vec<crate::domain::native_r3_handover_view::StaffPersonFacts>>
        {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn pms_recipients<'a>(
            &'a self,
            _actor: &'a HandoverActor,
        ) -> ViewFuture<'a, Vec<HandoverPerson>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn pms_source_version<'a>(
            &'a self,
            _actor: &'a HandoverActor,
            _id: &'a str,
        ) -> ViewFuture<'a, Option<i64>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct Versions;

    impl HandoverVersionsRead for Versions {
        fn versions<'a>(
            &'a self,
            _company: &'a str,
            _ids: &'a [String],
        ) -> ViewFuture<'a, Vec<(String, i64)>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    fn target() -> ViewTarget {
        ViewTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            company_id: "acme:001".into(),
        }
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        let owner = |target: ViewTarget| {
            (
                target,
                Arc::new(Facts) as Arc<dyn HandoverViewFacts>,
                Arc::new(Versions) as Arc<dyn HandoverVersionsRead>,
            )
        };
        assert!(configured(vec![owner(target())]).is_ok());
        assert!(configured(vec![owner(target()), owner(target())]).is_err());
        assert!(configured(vec![owner(ViewTarget {
            host: String::new(),
            ..target()
        })])
        .is_err());
    }

    #[test]
    fn envelope_keeps_the_seven_field_view() {
        let view = HandoverView {
            date: "2026-01-01".into(),
            owner_key: "[\"acme:001\",\"u-1\"]".into(),
            items: Vec::new(),
            default_ids: Vec::new(),
            people: Vec::new(),
            unavailable: true,
            reason: Some("No readable task work is available for a handover yet.".into()),
        };
        let value = envelope(&view);
        assert_eq!(value["data"]["date"], "2026-01-01");
        assert_eq!(value["data"]["ownerKey"], "[\"acme:001\",\"u-1\"]");
        assert_eq!(value["data"]["defaultIds"], serde_json::json!([]));
        assert_eq!(value["data"]["unavailable"], true);
    }

    #[test]
    fn rollback_headers_are_single_and_required() {
        let mut headers = HeaderMap::new();
        assert!(required(&headers, CONTEXT_COMPANY).is_err());
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("acme:001"));
        assert_eq!(required(&headers, CONTEXT_COMPANY).unwrap(), "acme:001");
        headers.append(CONTEXT_COMPANY, HeaderValue::from_static("acme:001"));
        assert!(required(&headers, CONTEXT_COMPANY).is_err());
    }
}
