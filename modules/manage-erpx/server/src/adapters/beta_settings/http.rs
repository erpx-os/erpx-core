//! Owner-local axum router for the native beta settings facts.
//!
//! The Host + Holding slug pair selects one exact registered target and that
//! target's own reader/pool; the Company and month headers supply the only
//! SQL binds. Missing or duplicate headers and unknown targets fail closed
//! with the same status mapping as the other owner routers. No TypeScript
//! business fallback exists behind this route.

use crate::adapters::beta_settings::application::{BetaSettingsQuery, load};
use crate::adapters::beta_settings::domain::{
    BetaSettingsResponse, configuration_invalid, invalid_request, missing, valid_month,
};
use crate::adapters::beta_settings::postgres::PgBetaSettingsQuery;
use crate::adapters::native_lane_34::domain::{valid_company_id, valid_slug};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, get, header, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_MONTH: HeaderName = HeaderName::from_static("x-erpx-context-month");

/// One exact registered Holding target. Duplicate or malformed pairs are
/// rejected at router construction; no prefix or wildcard resolution occurs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BetaSettingsTarget {
    pub host: String,
    pub holding_slug: String,
}

type Targets = BTreeMap<(String, String), Arc<dyn BetaSettingsQuery>>;

struct BetaSettingsState {
    targets: Targets,
}

/// Validate the exact distinct target set and insert each reader under its
/// own `(host, holding_slug)` key. Duplicate keys fail closed.
fn configure_targets(
    entries: Vec<(BetaSettingsTarget, Arc<dyn BetaSettingsQuery>)>,
) -> Result<Targets, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader) in entries {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), reader)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(configured)
}

fn from_targets(targets: Targets) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/manage-erpx/beta-settings",
            get(settings),
        )
        .with_state(Arc::new(BetaSettingsState { targets }))
}

/// Reader-injection constructor retained for tests and for composition code
/// that already owns reader instances. One reader is shared across targets.
pub fn router_with_reader(
    reader: Arc<dyn BetaSettingsQuery>,
    targets: Vec<BetaSettingsTarget>,
) -> Result<Router, BusinessError> {
    let configured = configure_targets(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )?;
    Ok(from_targets(configured))
}

/// Per-Holding constructor: every target carries its own database pool, so
/// composition binds one `PgBetaSettingsQuery` per Holding from that same
/// pool. Cross-Holding reads are impossible because the resolved reader
/// comes from the map entry that matched Host and slug.
pub fn router_for_holdings(
    targets: Vec<(BetaSettingsTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let entries = targets
        .into_iter()
        .map(|(target, pool)| {
            (
                target,
                Arc::new(PgBetaSettingsQuery::new(pool)) as Arc<dyn BetaSettingsQuery>,
            )
        })
        .collect();
    Ok(from_targets(configure_targets(entries)?))
}

/// Single-pool compatibility constructor. The caller supplies the pool; the
/// same pool is cloned for each registered target, preserving prior behavior.
pub fn router(pool: DatabasePool, targets: Vec<BetaSettingsTarget>) -> Result<Router, BusinessError> {
    router_for_holdings(
        targets
            .into_iter()
            .map(|target| (target, pool.clone()))
            .collect(),
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_request());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_request()))
        .transpose()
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

fn bounded<T: serde::Serialize>(body: T) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

async fn settings(
    State(state): State<Arc<BetaSettingsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let company = unique_header(request.headers(), CONTEXT_COMPANY)?
            .filter(|value| valid_company_id(value))
            .ok_or_else(invalid_request)?;
        let month = unique_header(request.headers(), CONTEXT_MONTH)?
            .filter(|value| valid_month(value))
            .ok_or_else(invalid_request)?;
        let facts = load(reader.as_ref(), company, month).await?;
        Ok::<_, BusinessError>(BetaSettingsResponse::from(facts))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::beta_settings::application::BetaSettingsFuture;
    use crate::adapters::beta_settings::domain::{
        BetaSettingsFacts, BetaSettingsPolicy, BetaSettingsUsage,
    };
    use erpx_platform_runtime_server::public::http_support::{Body, to_bytes};

    struct StaticReader {
        id: &'static str,
    }

    impl BetaSettingsQuery for StaticReader {
        fn settings<'a>(&'a self, company: &'a str, _month: &'a str) -> BetaSettingsFuture<'a> {
            let id = self.id.to_owned();
            let company = company.to_owned();
            Box::pin(async move {
                Ok(BetaSettingsFacts {
                    policy: Some(BetaSettingsPolicy {
                        company_id: company,
                        member_limit: 10,
                        branch_limit: 3,
                        ai_monthly_limit: 100,
                        storage_bytes: 1_000,
                        created_at: 1_700_000_000_000,
                    }),
                    usage: Some(BetaSettingsUsage {
                        requests: 2,
                        input_tokens: Some(11),
                        output_tokens: Some(13),
                    }),
                })
                .map(|facts| {
                    let _ = id;
                    facts
                })
            })
        }
    }

    fn acme() -> BetaSettingsTarget {
        BetaSettingsTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
        }
    }

    fn northstar() -> BetaSettingsTarget {
        BetaSettingsTarget {
            host: "northstar.example.test".to_owned(),
            holding_slug: "northstar".to_owned(),
        }
    }

    fn reader(id: &'static str) -> Arc<dyn BetaSettingsQuery> {
        Arc::new(StaticReader { id })
    }

    async fn call(
        state: Arc<BetaSettingsState>,
        host: &str,
        slug: &str,
        month: Option<&str>,
    ) -> Response {
        let mut builder = Request::builder()
            .header(header::HOST, host)
            .header(CONTEXT_COMPANY, "acme:co");
        if let Some(month) = month {
            builder = builder.header(CONTEXT_MONTH, month);
        }
        let request = builder.body(Body::empty()).expect("request");
        settings(State(state), Path(slug.to_owned()), request).await
    }

    #[test]
    fn rejects_unconfigured_and_duplicate_targets() {
        assert_eq!(
            configure_targets(Vec::<(BetaSettingsTarget, Arc<dyn BetaSettingsQuery>)>::new())
                .err().expect("config error"),
            configuration_invalid()
        );
        let mut bad_slug = acme();
        bad_slug.holding_slug = "Acme".to_owned();
        assert_eq!(
            configure_targets(vec![(bad_slug, reader("acme"))]).err().expect("config error"),
            configuration_invalid()
        );
        let duplicate = acme();
        assert_eq!(
            configure_targets(vec![
                (duplicate.clone(), reader("one")),
                (duplicate, reader("two")),
            ])
            .err().expect("config error"),
            configuration_invalid()
        );
        assert!(router_with_reader(reader("acme"), vec![acme()]).is_ok());
        assert!(configure_targets(vec![(acme(), reader("acme")), (northstar(), reader("north"))]).is_ok());
    }

    #[tokio::test]
    async fn route_uses_each_holdings_own_reader_and_binds_company_and_month() {
        let targets = configure_targets(vec![
            (acme(), reader("acme")),
            (northstar(), reader("northstar")),
        ])
        .expect("targets");
        let state = Arc::new(BetaSettingsState { targets });
        let response = call(state.clone(), "acme.example.test", "acme", Some("2026-01")).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        let body = String::from_utf8(bytes.to_vec()).expect("utf8");
        assert!(body.contains(r#""company_id":"acme:co""#));
        assert!(body.contains(r#""member_limit":10"#));
        assert!(body.contains(r#""requests":2"#));
        assert!(body.contains(r#""inputTokens":11"#));
    }

    #[tokio::test]
    async fn route_fails_closed_on_unknown_target_and_bad_month() {
        let targets = configure_targets(vec![(acme(), reader("acme"))]).expect("targets");
        let state = Arc::new(BetaSettingsState { targets });
        let unknown = call(state.clone(), "northstar.example.test", "northstar", Some("2026-01")).await;
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        let bad_month = call(state.clone(), "acme.example.test", "acme", Some("2026-13")).await;
        assert_eq!(bad_month.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let missing_month = call(state, "acme.example.test", "acme", None).await;
        assert_eq!(missing_month.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}
