//! Native HTTP ingress for the committed Quality read family.
//!
//! Composition registers exact `(Host, holding_slug)` targets and supplies the
//! owner's PostgreSQL reader for each Holding. A request can only reach the
//! reader bound to its exact target; the handler never builds a predicate,
//! opens a connection or calls a TypeScript reader.
use super::application::{
    FailClosedQualityReadActorPort, QualityRead, QualityReadActorPort, read_rows,
};
use super::domain;
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes, header, routing::post, serde_json, HeaderMap, HeaderValue, IntoResponse, Json,
    Path, Request, Response, Router, State, StatusCode,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

const MAX_BODY_BYTES: usize = 16 * 1024;

/// One registered Holding target. Both the Host header and the path slug must
/// match; no suffix or fallback target match is made.
pub struct NativeQualityReadTarget {
    pub host: String,
    pub holding_slug: String,
}

struct LaneState {
    targets: BTreeMap<(String, String), Arc<dyn QualityRead>>,
    actor: Arc<dyn QualityReadActorPort>,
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

fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(domain::invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| domain::invalid()))
        .transpose()
}

impl LaneState {
    fn with_readers(
        entries: Vec<(NativeQualityReadTarget, Arc<dyn QualityRead>)>,
    ) -> Result<Self, BusinessError> {
        Self::with_readers_and_actor(entries, Arc::new(FailClosedQualityReadActorPort))
    }

    fn with_readers_and_actor(
        entries: Vec<(NativeQualityReadTarget, Arc<dyn QualityRead>)>,
        actor: Arc<dyn QualityReadActorPort>,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for (target, reader) in entries {
            if !domain::valid_host(&target.host)
                || !domain::valid_slug(&target.holding_slug)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), reader)
                    .is_some()
            {
                return Err(domain::configuration_invalid());
            }
        }
        if configured.is_empty() {
            return Err(domain::configuration_invalid());
        }
        Ok(Self {
            targets: configured,
            actor,
        })
    }

    #[cfg(test)]
    fn new(
        reader: Arc<dyn QualityRead>,
        targets: Vec<NativeQualityReadTarget>,
    ) -> Result<Self, BusinessError> {
        Self::with_readers(
            targets
                .into_iter()
                .map(|target| (target, reader.clone()))
                .collect(),
        )
    }

    #[cfg(test)]
    fn reader_for(&self, host: &str, slug: &str) -> Option<&Arc<dyn QualityRead>> {
        self.targets.get(&(host.to_owned(), slug.to_owned()))
    }

    async fn read_inner(
        &self,
        headers: &HeaderMap,
        slug: &str,
        body: &[u8],
    ) -> Result<serde_json::Value, BusinessError> {
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|value| !value.is_empty())
            .ok_or_else(domain::missing)?;
        let reader = self
            .targets
            .get(&(host.to_owned(), slug.to_owned()))
            .ok_or_else(domain::missing)?;
        let actor = self.actor.actor(headers, host, slug).await?;
        if actor.department_id.is_some() || !actor.has("quality.read") {
            return Err(domain::forbidden());
        }
        if body.len() > MAX_BODY_BYTES {
            return Err(domain::invalid());
        }
        let value: serde_json::Value =
            serde_json::from_slice(body).map_err(|_| domain::invalid())?;
        let query = domain::parse_query(&value)?;
        if query.values.get(1).and_then(serde_json::Value::as_str)
            != Some(actor.company_id.as_str())
        {
            return Err(domain::forbidden());
        }
        let rows = read_rows(reader.as_ref(), &query).await?;
        Ok(serde_json::json!({"rows": rows}))
    }

    async fn read(&self, headers: &HeaderMap, slug: &str, body: &[u8]) -> Response {
        match self.read_inner(headers, slug, body).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }
}

/// Router over one owner reader per registered Holding. Composition supplies a
/// distinct `DatabasePool` for each Holding; this is the per-holding mount.
pub fn router_for_holdings(
    targets: Vec<(NativeQualityReadTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    router_with_readers(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    Arc::new(super::postgres::PgQualityRead::new(pool)) as Arc<dyn QualityRead>,
                )
            })
            .collect(),
    )
}

/// Router over one injected owner reader, kept for single-reader tests.
pub fn router_with_reader(
    reader: Arc<dyn QualityRead>,
    targets: Vec<NativeQualityReadTarget>,
) -> Result<Router, BusinessError> {
    router_with_readers(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )
}

pub fn router_with_readers(
    entries: Vec<(NativeQualityReadTarget, Arc<dyn QualityRead>)>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/quality/native-read",
            post(read),
        )
        .with_state(Arc::new(LaneState::with_readers(entries)?)))
}

pub fn router_for_holdings_with_actor(
    targets: Vec<(NativeQualityReadTarget, DatabasePool)>,
    actor: Arc<dyn QualityReadActorPort>,
) -> Result<Router, BusinessError> {
    router_with_readers_and_actor(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    Arc::new(super::postgres::PgQualityRead::new(pool)) as Arc<dyn QualityRead>,
                )
            })
            .collect(),
        actor,
    )
}

pub fn router_with_actor(
    reader: Arc<dyn QualityRead>,
    targets: Vec<NativeQualityReadTarget>,
    actor: Arc<dyn QualityReadActorPort>,
) -> Result<Router, BusinessError> {
    router_with_readers_and_actor(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
        actor,
    )
}

pub fn router_with_readers_and_actor(
    entries: Vec<(NativeQualityReadTarget, Arc<dyn QualityRead>)>,
    actor: Arc<dyn QualityReadActorPort>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/quality/native-read",
            post(read),
        )
        .with_state(Arc::new(LaneState::with_readers_and_actor(
            entries, actor,
        )?)))
}

async fn read(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), MAX_BODY_BYTES + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(domain::unavailable()),
    };
    state.read(&headers, &slug, &body).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_quality_read::application::{
        QualityReadActorFuture, QualityReadFuture,
    };
    use crate::adapters::native_quality_read_sql::RD_HOLD_EXISTS;
    use crate::application::quality::QualityActor;
    use erpx_platform_shared_server::public::{CompanyId, UserId};
    use serde_json::json;
    use std::{
        future::Future,
        sync::Mutex,
        task::{Context, Poll, Waker},
    };

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    struct Fake {
        fails: bool,
        calls: Mutex<Vec<(String, Vec<serde_json::Value>)>>,
    }

    impl QualityRead for Fake {
        fn rows<'a>(
            &'a self,
            kind: &'a str,
            values: Vec<serde_json::Value>,
        ) -> QualityReadFuture<'a, Vec<serde_json::Value>> {
            self.calls
                .lock()
                .expect("calls")
                .push((kind.to_owned(), values.clone()));
            Box::pin(async move {
                if self.fails {
                    return Err(domain::unavailable());
                }
                Ok(vec![json!({"?column?": 1})])
            })
        }
    }

    struct FakeActor {
        read: bool,
    }

    impl QualityReadActorPort for FakeActor {
        fn actor<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a str,
            _: &'a str,
        ) -> QualityReadActorFuture<'a> {
            let read = self.read;
            Box::pin(async move {
                Ok(QualityActor {
                    user_id: UserId::new("user-1").unwrap(),
                    company_id: CompanyId::new("company").unwrap(),
                    branch_id: None,
                    department_id: None,
                    permissions: if read {
                        vec!["quality.read".into()]
                    } else {
                        Vec::new()
                    },
                })
            })
        }
    }

    fn state(fails: bool) -> LaneState {
        actor_state(fails, true)
    }

    fn actor_state(fails: bool, read: bool) -> LaneState {
        LaneState::with_readers_and_actor(
            vec![(
                NativeQualityReadTarget {
                    host: "acme.example.com".into(),
                    holding_slug: "acme".into(),
                },
                Arc::new(Fake {
                    fails,
                    calls: Mutex::new(Vec::new()),
                }),
            )],
            Arc::new(FakeActor { read }),
        )
        .unwrap()
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "acme.example.com".parse().unwrap());
        headers
    }

    fn body() -> Vec<u8> {
        serde_json::to_vec(&json!({"kind": RD_HOLD_EXISTS, "values": ["hold-1", "company"]})).unwrap()
    }

    #[test]
    fn configuration_rejects_bad_and_duplicate_targets() {
        assert!(LaneState::new(
            Arc::new(Fake {
                fails: false,
                calls: Mutex::new(Vec::new())
            }),
            vec![NativeQualityReadTarget {
                host: String::new(),
                holding_slug: "acme".into()
            }],
        )
        .is_err());
        assert!(LaneState::new(
            Arc::new(Fake {
                fails: false,
                calls: Mutex::new(Vec::new())
            }),
            vec![]
        )
        .is_err());
        assert!(LaneState::new(
            Arc::new(Fake {
                fails: false,
                calls: Mutex::new(Vec::new())
            }),
            vec![
                NativeQualityReadTarget {
                    host: "h".into(),
                    holding_slug: "acme".into()
                },
                NativeQualityReadTarget {
                    host: "h".into(),
                    holding_slug: "acme".into()
                },
            ],
        )
        .is_err());
    }

    #[test]
    fn a_registered_target_returns_the_owner_rows() {
        let state = state(false);
        let response = block_on(state.read(&headers(), "acme", &body()));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let bytes = block_on(to_bytes(response.into_body(), 1 << 20)).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["rows"][0]["?column?"], 1);
    }

    #[test]
    fn an_unauthenticated_request_is_unavailable_before_any_read() {
        let state = LaneState::new(
            Arc::new(Fake {
                fails: false,
                calls: Mutex::new(Vec::new()),
            }),
            vec![NativeQualityReadTarget {
                host: "acme.example.com".into(),
                holding_slug: "acme".into(),
            }],
        )
        .unwrap();
        assert_eq!(
            block_on(state.read(&headers(), "acme", &body())).status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[test]
    fn a_foreign_company_bind_is_forbidden() {
        let state = state(false);
        let foreign =
            serde_json::to_vec(&json!({"kind": RD_HOLD_EXISTS, "values": ["hold-1", "other-company"]}))
                .unwrap();
        assert_eq!(
            block_on(state.read(&headers(), "acme", &foreign)).status(),
            StatusCode::FORBIDDEN
        );
    }

    #[test]
    fn an_actor_without_quality_read_is_forbidden() {
        let state = actor_state(false, false);
        assert_eq!(
            block_on(state.read(&headers(), "acme", &body())).status(),
            StatusCode::FORBIDDEN
        );
    }

    #[test]
    fn an_unregistered_host_or_slug_is_not_found() {
        let state = state(false);
        assert_eq!(
            block_on(state.read(&headers(), "other", &body())).status(),
            StatusCode::NOT_FOUND
        );
        let mut north = HeaderMap::new();
        north.insert(header::HOST, "north.example.com".parse().unwrap());
        assert_eq!(
            block_on(state.read(&north, "acme", &body())).status(),
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn an_invalid_body_is_unprocessable() {
        let state = state(false);
        for payload in [
            serde_json::to_vec(&json!({"kind": "unknown", "values": ["a"]})).unwrap(),
            serde_json::to_vec(&json!({"kind": RD_HOLD_EXISTS, "values": []})).unwrap(),
            serde_json::to_vec(&json!({"kind": RD_HOLD_EXISTS})).unwrap(),
            b"not json".to_vec(),
        ] {
            assert_eq!(
                block_on(state.read(&headers(), "acme", &payload)).status(),
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
    }

    #[test]
    fn an_unavailable_pool_is_service_unavailable() {
        let state = state(true);
        assert_eq!(
            block_on(state.read(&headers(), "acme", &body())).status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[test]
    fn two_holdings_route_to_two_distinct_injected_readers() {
        let entries: Vec<(NativeQualityReadTarget, Arc<dyn QualityRead>)> = vec![
            (
                NativeQualityReadTarget {
                    host: "north.example.com".into(),
                    holding_slug: "north".into(),
                },
                Arc::new(Fake {
                    fails: false,
                    calls: Mutex::new(Vec::new()),
                }),
            ),
            (
                NativeQualityReadTarget {
                    host: "acme.example.com".into(),
                    holding_slug: "acme".into(),
                },
                Arc::new(Fake {
                    fails: true,
                    calls: Mutex::new(Vec::new()),
                }),
            ),
        ];
        let state =
            LaneState::with_readers_and_actor(entries, Arc::new(FakeActor { read: true })).unwrap();
        assert!(!Arc::ptr_eq(
            state.reader_for("north.example.com", "north").unwrap(),
            state.reader_for("acme.example.com", "acme").unwrap()
        ));
        let mut north = headers();
        north.insert(header::HOST, "north.example.com".parse().unwrap());
        assert_eq!(
            block_on(state.read(&north, "north", &body())).status(),
            StatusCode::OK
        );
        assert_eq!(
            block_on(state.read(&headers(), "acme", &body())).status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }
}
