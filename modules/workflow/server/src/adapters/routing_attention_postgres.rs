//! PostgreSQL adapter for the owner-local routing-attention HTTP ingress.
//!
//! Mirrors `flow_http_postgres`: the router stays transport-only and this
//! adapter runs one scan through the composition-bound
//! [`RoutingAttentionPorts`] factory — owner rows, Company
//! organization-management authority, flow access and flow resolution stay
//! with their owners behind that port, exactly as the retained TS adapter
//! composes `workflowRecordPage` + `requireFlowAccess` + `resolveFlow`. The
//! factory receives a clone of this adapter's pool (plus both actors, see
//! below) and owns connection acquisition per port call, so snapshot
//! consistency is per-read, not per-scan. Pool failures surface from the
//! port calls as the ports owner's `ROUTING_ATTENTION_UNAVAILABLE`.
//! Both actors are resolved from the request headers by the
//! composition-supplied closure: the narrow [`RoutingAttentionActor`] the
//! manager gate reads, captured beside the full `FlowResolutionActor` the
//! flow ports need (`company_authority` binds the assignment id, flow
//! resolution binds role/permissions). This adapter mints no session,
//! actor, Company or permission.
use crate::adapters::routing_attention_http::{
    RoutingAttentionHttpBackend, RoutingAttentionHttpCommand, RoutingAttentionHttpFuture,
    RoutingAttentionHttpRequest, RoutingAttentionHttpResponse,
};
use crate::application::routing_attention::{
    RoutingAttentionActor, RoutingAttentionPorts, RoutingFuture, routing_attention,
};
use crate::domain::flow_resolution::FlowResolutionActor;
use crate::domain::routing_attention::{
    FlowKind, ROUTING_PAGE_SIZE, RoutingAttentionFlow, RoutingAttentionRow, RoutingQuery,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgPool;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Resolves both request actors from the headers: the narrow
/// [`RoutingAttentionActor`] for the manager gate, captured beside the
/// full [`FlowResolutionActor`] the flow ports bind.
pub type RoutingActorOf = Arc<
    dyn Fn(&HeaderMap) -> Result<(RoutingAttentionActor, FlowResolutionActor), BusinessError>
        + Send
        + Sync,
>;

/// Builds the owner ports for one scan from a clone of the adapter pool
/// and both resolved actors. The ports own connection acquisition per
/// call, so no borrowed connection crosses this factory boundary.
pub type RoutingPortsOf<S> =
    Arc<dyn Fn(PgPool, &RoutingAttentionActor, &FlowResolutionActor) -> S + Send + Sync>;

pub struct PgRoutingBackend<S> {
    pool: PgPool,
    ports_of: RoutingPortsOf<S>,
    actor_of: RoutingActorOf,
}

impl<S> PgRoutingBackend<S> {
    pub fn new(pool: PgPool, ports_of: RoutingPortsOf<S>, actor_of: RoutingActorOf) -> Self {
        Self {
            pool,
            ports_of,
            actor_of,
        }
    }
}

struct Buffered<S> {
    inner: S,
    after: String,
    max: String,
    done: bool,
    buf: VecDeque<RoutingAttentionRow>,
}

impl<S> Buffered<S> {
    fn new(inner: S, after: String) -> Self {
        Self {
            max: after.clone(),
            inner,
            after,
            done: false,
            buf: VecDeque::new(),
        }
    }
}

impl<S: RoutingAttentionPorts> RoutingAttentionPorts for Buffered<S> {
    fn rows<'a>(
        &'a mut self,
        company_id: &'a str,
        _after: &'a str,
        query: &'a RoutingQuery,
    ) -> RoutingFuture<'a, Vec<RoutingAttentionRow>> {
        Box::pin(async move {
            while !self.done {
                if self.buf.len() >= ROUTING_PAGE_SIZE
                    && self
                        .buf
                        .iter()
                        .take(ROUTING_PAGE_SIZE)
                        .map(|row| row.id.as_str())
                        .max()
                        > Some(self.max.as_str())
                {
                    break;
                }
                let page = self.inner.rows(company_id, &self.after, query).await?;
                if page.is_empty() {
                    self.done = true;
                    break;
                }
                let last = page.last().map_or_else(String::new, |row| row.id.clone());
                let short = page.len() < ROUTING_PAGE_SIZE;
                self.buf.extend(page);
                if short || last == self.after {
                    self.done = true;
                } else {
                    self.after.clone_from(&last);
                }
            }
            let taken = if self.done {
                self.buf.len()
            } else {
                ROUTING_PAGE_SIZE.min(self.buf.len())
            };
            let chunk: Vec<RoutingAttentionRow> = self.buf.drain(..taken).collect();
            if let Some(max) = chunk.iter().map(|row| row.id.as_str()).max() {
                if max > self.max.as_str() {
                    self.max = max.to_owned();
                }
            }
            Ok(chunk)
        })
    }

    fn company_authority<'a>(
        &'a mut self,
        actor: &'a RoutingAttentionActor,
    ) -> RoutingFuture<'a, bool> {
        self.inner.company_authority(actor)
    }

    fn flow_access<'a>(
        &'a mut self,
        actor: &'a RoutingAttentionActor,
        kind: FlowKind,
        id: &'a str,
    ) -> RoutingFuture<'a, ()> {
        self.inner.flow_access(actor, kind, id)
    }

    fn resolve_flow<'a>(
        &'a mut self,
        actor: &'a RoutingAttentionActor,
        kind: FlowKind,
        id: &'a str,
    ) -> RoutingFuture<'a, RoutingAttentionFlow> {
        self.inner.resolve_flow(actor, kind, id)
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ROUTING_ATTENTION_UNAVAILABLE",
        "The native routing-attention owner is unavailable.",
    )
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

impl<S: RoutingAttentionPorts> RoutingAttentionHttpBackend for PgRoutingBackend<S> {
    fn execute<'a>(
        &'a self,
        request: RoutingAttentionHttpRequest<'a>,
    ) -> RoutingAttentionHttpFuture<'a, RoutingAttentionHttpResponse> {
        Box::pin(async move {
            let RoutingAttentionHttpCommand::Read { query } = &request.command;
            let (actor, flow_actor) = (self.actor_of)(request.headers)?;
            let ports = (self.ports_of)(self.pool.clone(), &actor, &flow_actor);
            let mut ports = Buffered::new(ports, query.after.clone());
            let input = serde_json::json!({
                "kind": query.kind.as_str(),
                "after": query.after,
                "limit": query.limit,
            });
            let page = routing_attention(&mut ports, &actor, &input, now_ms()).await?;
            let data = serde_json::to_value(&page).map_err(|_| unavailable())?;
            Ok(RoutingAttentionHttpResponse { data })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::routing_attention_http::{
        RoutingAttentionHttpCommand, RoutingAttentionHttpRequest,
    };
    use crate::application::routing_attention::RoutingFuture;
    use crate::domain::routing_attention::{
        FlowKind, RoutingAttentionFlow, RoutingAttentionRow, RoutingQuery,
    };
    use std::sync::Mutex;

    struct Ports {
        seen: Arc<Mutex<Vec<String>>>,
        pool: PgPool,
        // When set, `rows` acquires from the factory pool first, mirroring
        // the composition ports (per-call acquire; failure → unavailable).
        check_pool: bool,
    }

    impl RoutingAttentionPorts for Ports {
        fn rows<'a>(
            &'a mut self,
            _company_id: &'a str,
            _after: &'a str,
            _query: &'a RoutingQuery,
        ) -> RoutingFuture<'a, Vec<RoutingAttentionRow>> {
            Box::pin(async move {
                if self.check_pool {
                    self.pool.acquire().await.map_err(|_| unavailable())?;
                }
                Ok(vec![RoutingAttentionRow {
                    id: "doc-1".into(),
                    title: Some("Expense 1".into()),
                    ..Default::default()
                }])
            })
        }

        fn company_authority<'a>(
            &'a mut self,
            _actor: &'a RoutingAttentionActor,
        ) -> RoutingFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }

        fn flow_access<'a>(
            &'a mut self,
            _actor: &'a RoutingAttentionActor,
            _kind: FlowKind,
            _id: &'a str,
        ) -> RoutingFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }

        fn resolve_flow<'a>(
            &'a mut self,
            _actor: &'a RoutingAttentionActor,
            _kind: FlowKind,
            _id: &'a str,
        ) -> RoutingFuture<'a, RoutingAttentionFlow> {
            self.seen.lock().unwrap().push("resolve".into());
            Box::pin(async move {
                Ok(RoutingAttentionFlow {
                    state: "draft".into(),
                    blocker: "Choose primary".into(),
                    can_manage: true,
                    action: Some("Approve".into()),
                    team: Some("Company".into()),
                    record_version: 3,
                    route_version: 1,
                })
            })
        }
    }

    fn backend(
        seen: Arc<Mutex<Vec<String>>>,
        actor_error: Option<BusinessError>,
        check_pool: bool,
    ) -> PgRoutingBackend<Ports> {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/erpx").unwrap();
        let ports_of: RoutingPortsOf<Ports> = Arc::new(move |pool, actor, flow_actor| {
            seen.lock().unwrap().push(format!(
                "ports:{}:{}",
                actor.user_id, flow_actor.assignment_id
            ));
            Ports {
                seen: seen.clone(),
                pool,
                check_pool,
            }
        });
        let actor_of: RoutingActorOf = Arc::new(move |_headers| match &actor_error {
            Some(error) => Err(error.clone()),
            None => Ok((
                RoutingAttentionActor::new("owner", "company", None, None),
                FlowResolutionActor {
                    user_id: "owner".into(),
                    company_id: "company".into(),
                    assignment_id: "assignment".into(),
                    role: "owner".into(),
                    branch_id: None,
                    department_id: None,
                    has_inventory_read: false,
                    has_commerce_read: false,
                    has_leave_evidence_read: false,
                    has_authority_context: false,
                    session_id: None,
                    authority_revision: None,
                    assignment_version: None,
                    role_revision: None,
                    identity_version: None,
                    emergency_until: None,
                    hr_appointment_version: None,
                    permissions: None,
                    display_name: None,
                },
            )),
        });
        PgRoutingBackend::new(pool, ports_of, actor_of)
    }

    fn request(headers: &HeaderMap) -> RoutingAttentionHttpRequest<'_> {
        RoutingAttentionHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            command: RoutingAttentionHttpCommand::Read {
                query: RoutingQuery {
                    kind: FlowKind::Expense,
                    after: String::new(),
                    limit: 25,
                },
            },
        }
    }

    #[tokio::test]
    async fn actor_error_propagates_before_pool_and_ports() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let denied = BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in to continue.",
        );
        let backend = backend(seen.clone(), Some(denied), false);
        let headers = HeaderMap::new();
        let error = backend.execute(request(&headers)).await.unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn dead_pool_pins_unavailable() {
        // The pool clone reaches the ports factory; its per-call acquire
        // fails on the dead pool and surfaces as the unavailable pin.
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(seen, None, true);
        let headers = HeaderMap::new();
        let error = backend.execute(request(&headers)).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "ROUTING_ATTENTION_UNAVAILABLE");
    }

    #[tokio::test]
    async fn scan_captures_both_actors_and_returns_the_page() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(seen.clone(), None, false);
        let headers = HeaderMap::new();
        let response = backend.execute(request(&headers)).await.unwrap();
        assert_eq!(response.data["kind"], "expense");
        assert_eq!(response.data["items"][0]["id"], "doc-1");
        let seen = seen.lock().unwrap();
        assert!(seen.iter().any(|entry| entry == "ports:owner:assignment"));
        assert!(seen.iter().any(|entry| entry == "resolve"));
    }

    struct Collation {
        ids: Vec<String>,
    }

    impl RoutingAttentionPorts for Collation {
        fn rows<'a>(
            &'a mut self,
            _company_id: &'a str,
            after: &'a str,
            _query: &'a RoutingQuery,
        ) -> RoutingFuture<'a, Vec<RoutingAttentionRow>> {
            let start = if after.is_empty() {
                0
            } else {
                self.ids
                    .iter()
                    .position(|id| id == after)
                    .map_or(0, |position| position + 1)
            };
            let rows = self.ids[start..]
                .iter()
                .take(ROUTING_PAGE_SIZE)
                .map(|id| RoutingAttentionRow {
                    id: id.clone(),
                    title: Some(id.clone()),
                    archived: id.starts_with('a'),
                    ..Default::default()
                })
                .collect();
            Box::pin(async move { Ok(rows) })
        }

        fn company_authority<'a>(
            &'a mut self,
            _actor: &'a RoutingAttentionActor,
        ) -> RoutingFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }

        fn flow_access<'a>(
            &'a mut self,
            _actor: &'a RoutingAttentionActor,
            _kind: FlowKind,
            _id: &'a str,
        ) -> RoutingFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }

        fn resolve_flow<'a>(
            &'a mut self,
            _actor: &'a RoutingAttentionActor,
            _kind: FlowKind,
            id: &'a str,
        ) -> RoutingFuture<'a, RoutingAttentionFlow> {
            let blocker = if id == "c-blocker" {
                "Repair routing."
            } else {
                ""
            };
            Box::pin(async move {
                Ok(RoutingAttentionFlow {
                    state: "draft".into(),
                    blocker: blocker.into(),
                    can_manage: true,
                    action: None,
                    team: None,
                    record_version: 1,
                    route_version: 1,
                })
            })
        }
    }

    fn collation_backend() -> PgRoutingBackend<Collation> {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/erpx").unwrap();
        let ports_of: RoutingPortsOf<Collation> = Arc::new(move |_pool, _actor, _flow_actor| {
            Collation {
                ids: (0..100)
                    .map(|index| format!("a{index:03}"))
                    .chain((0..100).map(|index| format!("B{index:03}")))
                    .chain(std::iter::once("c-blocker".to_owned()))
                    .collect(),
            }
        });
        let actor_of: RoutingActorOf = Arc::new(move |_headers| {
            Ok((
                RoutingAttentionActor::new("owner", "company", None, None),
                FlowResolutionActor {
                    user_id: "owner".into(),
                    company_id: "company".into(),
                    assignment_id: "assignment".into(),
                    role: "owner".into(),
                    branch_id: None,
                    department_id: None,
                    has_inventory_read: false,
                    has_commerce_read: false,
                    has_leave_evidence_read: false,
                    has_authority_context: false,
                    session_id: None,
                    authority_revision: None,
                    assignment_version: None,
                    role_revision: None,
                    identity_version: None,
                    emergency_until: None,
                    hr_appointment_version: None,
                    permissions: None,
                    display_name: None,
                },
            ))
        });
        PgRoutingBackend::new(pool, ports_of, actor_of)
    }

    #[tokio::test]
    async fn collation_pages_do_not_skip_past_byte_no_progress_page() {
        let backend = collation_backend();
        let headers = HeaderMap::new();
        let response = backend.execute(request(&headers)).await.unwrap();
        assert_eq!(response.data["items"].as_array().unwrap().len(), 1);
        assert_eq!(response.data["items"][0]["id"], "c-blocker");
        assert!(response.data["nextAfter"].is_null());
    }
}
