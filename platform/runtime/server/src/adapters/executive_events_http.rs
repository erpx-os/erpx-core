//! Owner-local HTTP ingress for the Executive report events stream
//! (`GET /api/v1/holdings/{holdingSlug}/executive/{id}/events`).
//!
//! Mirrors the retained SSE tick in the catch-all route: initial
//! `reportAccess` gate before the stream opens, then per-tick access
//! re-read + distribution-publisher recheck + work-revision hash, a
//! `: heartbeat` when unchanged, `revoked`/`reconnect` terminal frames on
//! failure, a 3 s tick and a 50 s stream stop. Actor resolution and the
//! three facts stay composition responsibilities behind
//! [`ExecutiveEventsBackend`]; this router mints no session and executes
//! no SQL. The lead mounts it beside the collaboration report router.
use crate::application::executive_events::{
    EventsActor, ExecutiveEventsPort, ReportAccessView, tick,
};
use crate::domain::executive_events::{MAX_STREAM_MS, TICK_MS, terminal_frame};
use crate::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::Body, get, header, json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type ExecutiveEventsBackendFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition-owned actor resolution plus the tick facts. The router
/// never inspects the actor beyond handing it back to the port.
pub trait ExecutiveEventsBackend: ExecutiveEventsPort + Send + Sync {
    /// `requireWorkContext(holdingSlug)` for this request's credentials.
    fn resolve_actor<'a>(
        &'a self,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> ExecutiveEventsBackendFuture<'a, EventsActor>;
}

/// Stream cadence; the defaults are the retained 3 s tick / 50 s stop.
#[derive(Clone, Copy, Debug)]
pub struct EventsTiming {
    pub tick: Duration,
    pub max: Duration,
}

impl Default for EventsTiming {
    fn default() -> Self {
        Self {
            tick: Duration::from_millis(TICK_MS),
            max: Duration::from_millis(MAX_STREAM_MS),
        }
    }
}

struct ExecutiveEventsState {
    backend: Arc<dyn ExecutiveEventsBackend>,
    timing: EventsTiming,
}

/// Build the owner router for the events sub-path. The lead mounts the
/// returned Router (beside the collaboration `executive_report_router`).
pub fn executive_events_router(
    backend: Arc<dyn ExecutiveEventsBackend>,
    timing: EventsTiming,
) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/events",
            get(events),
        )
        .with_state(Arc::new(ExecutiveEventsState { backend, timing }))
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
    let mut response = (
        status(error.kind),
        Json(json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

struct StreamState {
    backend: Arc<dyn ExecutiveEventsBackend>,
    actor: EventsActor,
    report_id: String,
    last: String,
    started: Instant,
    first: bool,
    done: bool,
}

async fn events(
    State(state): State<Arc<ExecutiveEventsState>>,
    Path((holding_slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers();
    let actor = match state.backend.resolve_actor(&holding_slug, headers).await {
        Ok(actor) => actor,
        Err(error) => return error_response(error),
    };
    // Retained order: the initial access gate runs before the stream opens.
    if let Err(error) = state.backend.report_access(&actor, &report_id).await {
        return error_response(error);
    }
    let last = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let timing = state.timing;
    let stream = futures_util::stream::unfold(
        StreamState {
            backend: state.backend.clone(),
            actor,
            report_id,
            last,
            started: Instant::now(),
            first: true,
            done: false,
        },
        move |mut state: StreamState| async move {
            if state.done {
                return None;
            }
            if !state.first {
                tokio::time::sleep(timing.tick).await;
            }
            state.first = false;
            match tick(
                state.backend.as_ref(),
                &state.actor,
                &state.report_id,
                &state.last,
            )
            .await
            {
                Ok(settled) => {
                    state.last = settled.revision;
                    if state.started.elapsed() > timing.max {
                        state.done = true;
                    }
                    Some((Ok::<String, std::convert::Infallible>(settled.frame), state))
                }
                Err(error) => {
                    state.done = true;
                    Some((
                        Ok::<String, std::convert::Infallible>(terminal_frame(&error).to_owned()),
                        state,
                    ))
                }
            }
        },
    );
    let mut response = Response::new(Body::from_stream(stream));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );
    headers.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::executive_events::ExecutiveEventsFuture;
    use crate::domain::executive_events::revision_hash;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Fake {
        access_calls: AtomicUsize,
        deny_initial: bool,
        fail_after_gate: bool,
        fail_revisions: bool,
    }

    fn not_found() -> BusinessError {
        BusinessError::new(
            FailureKind::NotFound,
            "REPORT_NOT_FOUND",
            "This report is unavailable or has not been shared with you.",
        )
    }

    impl ExecutiveEventsPort for Fake {
        fn report_access<'a>(
            &'a self,
            _actor: &'a EventsActor,
            _report_id: &'a str,
        ) -> ExecutiveEventsFuture<'a, ReportAccessView> {
            Box::pin(async move {
                let call = self.access_calls.fetch_add(1, Ordering::SeqCst) + 1;
                if self.deny_initial || (self.fail_after_gate && call > 1) {
                    if self.fail_after_gate && !self.deny_initial {
                        Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "FORBIDDEN",
                            "access changed",
                        ))
                    } else {
                        Err(not_found())
                    }
                } else {
                    Ok(ReportAccessView {
                        report_version: 2,
                        share_version: None,
                        distribution_publisher_json: None,
                    })
                }
            })
        }
        fn require_distributor<'a>(
            &'a self,
            _actor: &'a EventsActor,
            _publisher_json: &'a str,
        ) -> ExecutiveEventsFuture<'a, ()> {
            Box::pin(async { Ok(()) })
        }
        fn work_revisions<'a>(
            &'a self,
            _actor: &'a EventsActor,
        ) -> ExecutiveEventsFuture<'a, Value> {
            Box::pin(async move {
                if self.fail_revisions {
                    Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "NATIVE_WORK_UNAVAILABLE",
                        "revisions unavailable",
                    ))
                } else {
                    Ok(json!([{"r": 1}]))
                }
            })
        }
    }

    impl ExecutiveEventsBackend for Fake {
        fn resolve_actor<'a>(
            &'a self,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> ExecutiveEventsBackendFuture<'a, EventsActor> {
            Box::pin(async { Ok(EventsActor { work: json!({}) }) })
        }
    }

    async fn start(fake: Arc<Fake>) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let timing = EventsTiming {
            tick: Duration::from_millis(10),
            max: Duration::from_millis(35),
        };
        let router = executive_events_router(fake, timing);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = crate::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    async fn raw_get(addr: std::net::SocketAddr, extra_headers: &str) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let raw = format!(
            "GET /api/v1/holdings/acme/executive/rep-1/events HTTP/1.1\r\nHost: 127.0.0.1\r\n{extra_headers}Connection: close\r\n\r\n"
        );
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap();
        (status, text)
    }

    fn expected_hash() -> String {
        revision_hash(&json!([{"r": 1}]), 2, None)
    }

    #[tokio::test]
    async fn stream_emits_revision_then_heartbeats_until_stop() {
        let (addr, server) = start(Arc::new(Fake::default())).await;
        let (status, text) = raw_get(addr, "").await;
        assert_eq!(status, 200);
        assert!(text.to_ascii_lowercase().contains("text/event-stream"));
        assert!(text.contains(&format!("id: {}\nevent: revision", expected_hash())));
        assert!(text.contains(": heartbeat"));
        assert!(!text.contains("event: revoked"));
        server.abort();
    }

    #[tokio::test]
    async fn last_event_id_match_starts_with_heartbeat() {
        let (addr, server) = start(Arc::new(Fake::default())).await;
        let (status, text) =
            raw_get(addr, &format!("Last-Event-ID: {}\r\n", expected_hash())).await;
        assert_eq!(status, 200);
        assert!(!text.contains("event: revision"));
        assert!(text.contains(": heartbeat"));
        server.abort();
    }

    #[tokio::test]
    async fn initial_denial_is_json_not_stream() {
        let (addr, server) = start(Arc::new(Fake {
            deny_initial: true,
            ..Fake::default()
        }))
        .await;
        let (status, text) = raw_get(addr, "").await;
        assert_eq!(status, 404);
        assert!(text.contains("REPORT_NOT_FOUND"));
        assert!(!text.contains("event: revision"));
        server.abort();
    }

    #[tokio::test]
    async fn mid_stream_denial_revokes_and_unavailable_reconnects() {
        let (addr, server) = start(Arc::new(Fake {
            fail_after_gate: true,
            ..Fake::default()
        }))
        .await;
        let (status, text) = raw_get(addr, "").await;
        assert_eq!(status, 200);
        assert!(text.contains("event: revoked"));
        assert!(!text.contains("event: reconnect"));
        server.abort();

        let (addr, server) = start(Arc::new(Fake {
            fail_revisions: true,
            ..Fake::default()
        }))
        .await;
        let (status, text) = raw_get(addr, "").await;
        assert_eq!(status, 200);
        assert!(text.contains("event: reconnect"));
        server.abort();
    }
}
