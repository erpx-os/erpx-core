//! Owner-local Projects facade for the project-worker-startup family
//! (`/api/v1/holdings/{holding_slug}/people/project-worker-startup[...]`).
//!
//! Execution stays with the People/Payroll owner ports: the six
//! workspace/accounts/prepare/preview/submit/cancel branches run on
//! `native_r3_project_worker_startup` (the `projects` twin of the shared
//! worker-startup engine over `PgWsPoolBackend`, four People-owned
//! statements in its `postgres` store) and the `people` options read runs
//! on `native_r3_worker_people_options`. This facade only binds exact
//! registered Holding targets to those ports and merges the two owner
//! routers; it executes no SQL and carries no TypeScript fallback.
//!
//! The people-options owner router also serves the Learning twin path,
//! so composition has two mounts: the full router below, or
//! `project_worker_startup_router_without_people` beside the existing
//! people-options mount. Merging both full routers would duplicate the
//! project `people` route.

use erpx_commercial_server::public::purchases::CommercialCatalogue;
use erpx_people_payroll_server::public::native_r3_learning_worker_startup::PgWsPoolBackend;
use erpx_people_payroll_server::public::native_r3_project_worker_startup::{
    PgWorkerStartupStore, ProjectWorkerStartupEngine, UnconfiguredWorkerStartupAuthority,
    WorkerStartupEnginePort, WorkerStartupPorts, WorkerStartupTarget,
};
use erpx_people_payroll_server::public::native_r3_worker_people_options::{
    PgWorkerPeopleOptionsRead, WorkerPeopleOptionsRead, WorkerPeopleOptionsTarget,
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

pub use erpx_people_payroll_server::public::native_r3_project_worker_startup::{
    WorkerStartupActor, WorkerStartupAuthority, WorkerStartupAuthorityRequest, WorkerStartupFuture,
    WorkerStartupStorePort,
};
pub use erpx_people_payroll_server::public::native_r3_worker_people_options::{
    PeopleFuture, WorkerPersonOption,
};

/// One exact registered Holding bound to prebuilt People/Payroll ports.
pub struct ProjectWorkerStartupTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub ports: Arc<WorkerStartupPorts>,
    pub people: Arc<dyn WorkerPeopleOptionsRead>,
}

/// One exact registered Holding bound to Holding/control pools and the
/// commercial catalogue; the Pg ports are constructed per target.
pub struct ProjectWorkerStartupPgTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub pool: DatabasePool,
    pub control_pool: DatabasePool,
    pub catalogue: CommercialCatalogue,
    pub holding_id: String,
}

fn startup_target(target: &ProjectWorkerStartupTarget) -> WorkerStartupTarget {
    WorkerStartupTarget {
        host: target.host.clone(),
        holding_slug: target.holding_slug.clone(),
        origin: target.origin.clone(),
    }
}

fn people_target(target: &ProjectWorkerStartupTarget) -> WorkerPeopleOptionsTarget {
    WorkerPeopleOptionsTarget {
        host: target.host.clone(),
        holding_slug: target.holding_slug.clone(),
    }
}

/// Full seven-branch router: the six startup branches plus the `people`
/// options read, merged from the two People/Payroll owner routers.
pub fn project_worker_startup_router(
    targets: Vec<ProjectWorkerStartupTarget>,
) -> Result<Router, BusinessError> {
    project_worker_startup_router_with_authority(
        targets
            .into_iter()
            .map(|target| {
                (
                    target,
                    Arc::new(UnconfiguredWorkerStartupAuthority)
                        as Arc<dyn WorkerStartupAuthority>,
                )
            })
            .collect(),
    )
}

pub fn project_worker_startup_router_with_authority(
    targets: Vec<(ProjectWorkerStartupTarget, Arc<dyn WorkerStartupAuthority>)>,
) -> Result<Router, BusinessError> {
    let startup = erpx_people_payroll_server::public::native_r3_project_worker_startup::router_with_authority(
        targets
            .iter()
            .map(|(target, authority)| {
                (startup_target(target), target.ports.clone(), authority.clone())
            })
            .collect(),
    )?;
    let people =
        erpx_people_payroll_server::public::native_r3_worker_people_options::router_with_authority(
            targets
                .iter()
                .map(|(target, authority)| {
                    (
                        people_target(target),
                        target.people.clone(),
                        authority.clone(),
                    )
                })
                .collect(),
        )?;
    Ok(startup.merge(people))
}

/// Six-branch router without `people`, for composition mounts that keep
/// the existing people-options router (which also serves Learning).
pub fn project_worker_startup_router_without_people(
    targets: Vec<ProjectWorkerStartupTarget>,
) -> Result<Router, BusinessError> {
    project_worker_startup_router_without_people_with_authority(
        targets
            .into_iter()
            .map(|target| {
                (
                    target,
                    Arc::new(UnconfiguredWorkerStartupAuthority)
                        as Arc<dyn WorkerStartupAuthority>,
                )
            })
            .collect(),
    )
}

pub fn project_worker_startup_router_without_people_with_authority(
    targets: Vec<(ProjectWorkerStartupTarget, Arc<dyn WorkerStartupAuthority>)>,
) -> Result<Router, BusinessError> {
    erpx_people_payroll_server::public::native_r3_project_worker_startup::router_with_authority(
        targets
            .iter()
            .map(|(target, authority)| {
                (startup_target(target), target.ports.clone(), authority.clone())
            })
            .collect(),
    )
}

fn pg_targets(
    targets: Vec<ProjectWorkerStartupPgTarget>,
) -> Vec<(ProjectWorkerStartupTarget, Arc<dyn WorkerStartupAuthority>)> {
    pg_targets_with_authority(
        targets
            .into_iter()
            .map(|target| {
                (
                    target,
                    Arc::new(UnconfiguredWorkerStartupAuthority)
                        as Arc<dyn WorkerStartupAuthority>,
                )
            })
            .collect(),
    )
}

fn pg_targets_with_authority(
    targets: Vec<(ProjectWorkerStartupPgTarget, Arc<dyn WorkerStartupAuthority>)>,
) -> Vec<(ProjectWorkerStartupTarget, Arc<dyn WorkerStartupAuthority>)> {
    targets
        .into_iter()
        .map(|(target, authority)| {
            let backend = Arc::new(PgWsPoolBackend::new(
                target.pool.clone(),
                target.control_pool,
                target.catalogue,
                target.holding_id,
            ));
            let writes: Arc<dyn WorkerStartupStorePort> =
                Arc::new(PgWorkerStartupStore::new(target.pool.clone()));
            let engine: Arc<dyn WorkerStartupEnginePort> =
                Arc::new(ProjectWorkerStartupEngine::new(backend, writes));
            (
                ProjectWorkerStartupTarget {
                    host: target.host,
                    holding_slug: target.holding_slug,
                    origin: target.origin,
                    ports: WorkerStartupPorts::with_pg(target.pool.clone(), engine),
                    people: Arc::new(PgWorkerPeopleOptionsRead::new(target.pool)),
                },
                authority,
            )
        })
        .collect()
}

/// Full seven-branch router over production Pg ports, one per Holding.
pub fn project_worker_startup_router_for_holdings(
    targets: Vec<ProjectWorkerStartupPgTarget>,
) -> Result<Router, BusinessError> {
    project_worker_startup_router_with_authority(pg_targets(targets))
}

pub fn project_worker_startup_router_for_holdings_with_authority(
    targets: Vec<(ProjectWorkerStartupPgTarget, Arc<dyn WorkerStartupAuthority>)>,
) -> Result<Router, BusinessError> {
    project_worker_startup_router_with_authority(pg_targets_with_authority(targets))
}

/// Six-branch Pg router without `people` (see `..._without_people`).
pub fn project_worker_startup_router_for_holdings_without_people(
    targets: Vec<ProjectWorkerStartupPgTarget>,
) -> Result<Router, BusinessError> {
    project_worker_startup_router_without_people_with_authority(pg_targets(targets))
}

pub fn project_worker_startup_router_for_holdings_without_people_with_authority(
    targets: Vec<(ProjectWorkerStartupPgTarget, Arc<dyn WorkerStartupAuthority>)>,
) -> Result<Router, BusinessError> {
    project_worker_startup_router_without_people_with_authority(pg_targets_with_authority(
        targets,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_people_payroll_server::public::native_r3_project_worker_startup::{
        WorkerStartupActor, WorkerStartupAuthorityRequest, WorkerStartupSelection, valid_id,
    };
    use erpx_platform_runtime_server::public::http_support::Router;
    use serde_json::{Value, json};
    use std::sync::Arc;

    struct FakeEngine;

    impl WorkerStartupEnginePort for FakeEngine {
        fn workspace<'a>(
            &'a self,
            _: &'a WorkerStartupActor,
            selection: &'a WorkerStartupSelection,
        ) -> WorkerStartupFuture<'a, Value> {
            let account = selection.account_id.clone().unwrap_or_default();
            Box::pin(async move {
                Ok(
                    json!({"companyId": "acme-co", "accountId": account, "readiness": "selection-required"}),
                )
            })
        }

        fn accounts<'a>(
            &'a self,
            _: &'a WorkerStartupActor,
            query: &'a str,
        ) -> WorkerStartupFuture<'a, Value> {
            let query = query.to_owned();
            Box::pin(
                async move { Ok(json!({"companyId": "acme-co", "accounts": [], "query": query})) },
            )
        }

        fn prepare<'a>(
            &'a self,
            _: &'a WorkerStartupActor,
            _: &'a Value,
            key: &'a str,
        ) -> WorkerStartupFuture<'a, Value> {
            let key = key.to_owned();
            Box::pin(async move { Ok(json!({"id": format!("person-{key}"), "version": 1})) })
        }

        fn preview<'a>(
            &'a self,
            _: &'a WorkerStartupActor,
            _: &'a str,
            _: &'a Value,
        ) -> WorkerStartupFuture<'a, Value> {
            Box::pin(
                async move { Ok(json!({"token": "a".repeat(64), "ready": true, "blockers": []})) },
            )
        }

        fn submit<'a>(
            &'a self,
            _: &'a WorkerStartupActor,
            _: &'a str,
            _: &'a Value,
            key: &'a str,
        ) -> WorkerStartupFuture<'a, Value> {
            let key = key.to_owned();
            Box::pin(async move {
                Ok(json!({"id": format!("lifecycle-{key}"), "version": 1, "status": "scheduled"}))
            })
        }

        fn cancel<'a>(
            &'a self,
            _: &'a WorkerStartupActor,
            _: &'a str,
            case_id: &'a str,
            _: &'a Value,
            _: &'a str,
        ) -> WorkerStartupFuture<'a, Value> {
            let case_id = case_id.to_owned();
            Box::pin(async move { Ok(json!({"id": case_id, "status": "cancelled"})) })
        }
    }

    struct FakeWrites;

    impl WorkerStartupStorePort for FakeWrites {
        fn execute<'a>(&'a self, _: &'a str, _: &'a [Value]) -> WorkerStartupFuture<'a, u64> {
            Box::pin(async move { Ok(1) })
        }
    }

    struct FakePeople;

    impl WorkerPeopleOptionsRead for FakePeople {
        fn people<'a>(
            &'a self,
            company: &'a str,
            _: &'a str,
        ) -> PeopleFuture<'a, Vec<WorkerPersonOption>> {
            let company = company.to_owned();
            Box::pin(async move {
                Ok(vec![WorkerPersonOption {
                    id: "p-1".into(),
                    legal_name: format!("Ada {company}"),
                    version: 3,
                    engagement_id: "e-1".into(),
                    engagement_version: 2,
                }])
            })
        }
    }

    struct HeaderAuthority;

    impl WorkerStartupAuthority for HeaderAuthority {
        fn authorize<'a>(
            &'a self,
            request: &'a WorkerStartupAuthorityRequest,
        ) -> WorkerStartupFuture<'a, WorkerStartupActor> {
            let headers = request.headers.clone();
            Box::pin(async move {
                use erpx_platform_runtime_server::public::http_support::HeaderName;
                let one = |name: &'static str| {
                    let mut values = headers.get_all(HeaderName::from_static(name)).iter();
                    let first = values.next();
                    if values.next().is_some() {
                        return Err(BusinessError::invalid("VALIDATION_FAILED", "Duplicate header."));
                    }
                    match first {
                        Some(value) => value
                            .to_str()
                            .map_err(|_| BusinessError::invalid("VALIDATION_FAILED", "Invalid header.")),
                        None => Err(BusinessError::invalid("VALIDATION_FAILED", "Missing context header.")),
                    }
                };
                let required = |name: &'static str| {
                    one(name).and_then(|value| {
                        if valid_id(value) {
                            Ok(value.to_owned())
                        } else {
                            Err(BusinessError::invalid("VALIDATION_FAILED", "Missing context header."))
                        }
                    })
                };
                let permissions: Vec<String> = one("x-erpx-context-permissions")
                    .map(|raw| {
                        raw.split(',')
                            .map(|p| p.trim().to_owned())
                            .filter(|p| !p.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                Ok(WorkerStartupActor {
                    company_id: required("x-erpx-context-company")?,
                    user_id: required("x-erpx-context-user")?,
                    assignment_id: required("x-erpx-context-assignment")?,
                    iam: json!({"permissions": permissions.clone()}),
                    permissions,
                    role: String::new(),
                    branch_id: None,
                    department_id: None,
                    authority: None,
                    assignment_scope_kind: String::new(),
                    assignment_scope_node_id: None,
                })
            })
        }
    }

    struct FixedAuthority(WorkerStartupActor);

    impl WorkerStartupAuthority for FixedAuthority {
        fn authorize<'a>(
            &'a self,
            _request: &'a WorkerStartupAuthorityRequest,
        ) -> WorkerStartupFuture<'a, WorkerStartupActor> {
            let actor = self.0.clone();
            Box::pin(async move { Ok(actor) })
        }
    }

    struct RecordingPeople(Arc<std::sync::Mutex<Vec<String>>>);

    impl WorkerPeopleOptionsRead for RecordingPeople {
        fn people<'a>(
            &'a self,
            company: &'a str,
            _: &'a str,
        ) -> PeopleFuture<'a, Vec<WorkerPersonOption>> {
            self.0.lock().unwrap().push(company.to_owned());
            Box::pin(async move {
                Ok(vec![WorkerPersonOption {
                    id: "p-1".into(),
                    legal_name: "Ada".into(),
                    version: 3,
                    engagement_id: "e-1".into(),
                    engagement_version: 2,
                }])
            })
        }
    }

    fn actor(permissions: Vec<String>) -> WorkerStartupActor {
        WorkerStartupActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            iam: json!({}),
            permissions,
            role: String::new(),
            branch_id: None,
            department_id: None,
            authority: None,
            assignment_scope_kind: String::new(),
            assignment_scope_node_id: None,
        }
    }

    fn target_with_people(people: Arc<dyn WorkerPeopleOptionsRead>) -> ProjectWorkerStartupTarget {
        ProjectWorkerStartupTarget { people, ..target() }
    }

    fn full_router_with(
        target: ProjectWorkerStartupTarget,
        authority: Arc<dyn WorkerStartupAuthority>,
    ) -> Router {
        super::project_worker_startup_router_with_authority(vec![(target, authority)]).unwrap()
    }

    fn full_router() -> Router {
        super::project_worker_startup_router_with_authority(vec![(
            target(),
            Arc::new(HeaderAuthority) as Arc<dyn WorkerStartupAuthority>,
        )])
        .unwrap()
    }

    fn target() -> ProjectWorkerStartupTarget {
        ProjectWorkerStartupTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
            ports: Arc::new(WorkerStartupPorts {
                engine: Arc::new(FakeEngine),
                writes: Arc::new(FakeWrites),
            }),
            people: Arc::new(FakePeople),
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let code = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (code, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    async fn serve(router: Router, raw: String) -> (u16, Value) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let result = http(addr, raw).await;
        server.abort();
        result
    }

    fn get(path: &str, extra: &str) -> String {
        format!(
            "GET {path} HTTP/1.1\r\nHost: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: people.manage,organization.manage\r\nConnection: close\r\n{extra}\r\n"
        )
    }

    fn post(path: &str, body: &str, extra: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: people.manage,organization.manage\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{body}",
            body.len()
        )
    }

    fn context() -> String {
        "a".repeat(64)
    }

    #[tokio::test]
    async fn full_router_serves_all_seven_branches() {
        let base = "/api/v1/holdings/acme/people/project-worker-startup";
        let (code, body) = serve(
            full_router(),
            get(base, ""),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["readiness"], "selection-required");

        let (code, body) = serve(
            full_router(),
            get(&format!("{base}/accounts?query=Ada"), ""),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["query"], "Ada");

        let (code, body) = serve(
            full_router(),
            get(&format!("{base}/people?query=Ada"), ""),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["people"][0]["legalName"], "Ada acme-co");

        let prepare = format!(
            r#"{{"mode":"link","accountId":"acct-1","personId":"p-1","expectedVersion":2,"expectedEngagementVersion":1,"contextKey":"{}","reason":"Link the prepared worker"}}"#,
            context()
        );
        let (code, body) = serve(
            full_router(),
            post(
                &format!("{base}/prepare"),
                &prepare,
                "Origin: https://acme.test\r\nIdempotency-Key: route-key\r\n",
            ),
        )
        .await;
        assert_eq!(code, 201);
        assert_eq!(body["data"]["id"], "person-route-key");

        let placement = format!(
            r#"{{"positionId":"pos-1","managerPersonId":null,"effectiveAt":1798761600000,"timezone":"Asia/Bangkok","reason":"Project placement","expectedVersion":0,"contextKey":"{}"}}"#,
            context()
        );
        let (code, body) = serve(
            full_router(),
            post(
                &format!("{base}/p-1/placement/preview"),
                &placement,
                "Origin: https://acme.test\r\n",
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["ready"], true);

        let submit = format!(
            "{},\"token\":\"{}\"}}",
            placement.trim_end_matches('}'),
            context()
        );
        let (code, body) = serve(
            full_router(),
            post(
                &format!("{base}/p-1/placement/submit"),
                &submit,
                "Origin: https://acme.test\r\nIdempotency-Key: route-key\r\n",
            ),
        )
        .await;
        assert_eq!(code, 201);
        assert_eq!(body["data"]["status"], "scheduled");

        let (code, body) = serve(
            full_router(),
            post(
                &format!("{base}/p-1/placements/case-1/cancel"),
                r#"{"expectedVersion":3}"#,
                "Origin: https://acme.test\r\nIdempotency-Key: route-key\r\n",
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"], json!({"id": "case-1", "status": "cancelled"}));
    }

    #[tokio::test]
    async fn people_leg_denies_org_only_and_zero_perm_actors() {
        let base = "/api/v1/holdings/acme/people/project-worker-startup";
        for permissions in [vec!["organization.manage".to_owned()], Vec::new()] {
            let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let router = full_router_with(
                target_with_people(Arc::new(RecordingPeople(seen.clone()))),
                Arc::new(FixedAuthority(actor(permissions))),
            );
            let (code, body) = serve(router, get(&format!("{base}/people?query=Ada"), "")).await;
            assert_eq!(code, 403);
            assert_eq!(body["error"]["code"], "HR_SETTINGS_FORBIDDEN");
            assert!(seen.lock().unwrap().is_empty());
        }
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = full_router_with(
            target_with_people(Arc::new(RecordingPeople(seen.clone()))),
            Arc::new(FixedAuthority(actor(vec![
                "people.manage".into(),
                "organization.manage".into(),
            ]))),
        );
        let (code, body) = serve(router, get(&format!("{base}/people?query=Ada"), "")).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["people"][0]["legalName"], "Ada");
        assert_eq!(seen.lock().unwrap().as_slice(), ["acme-co"]);
    }

    #[tokio::test]
    async fn unconfigured_router_denies_people_leg() {
        let base = "/api/v1/holdings/acme/people/project-worker-startup";
        let (code, body) = serve(
            super::project_worker_startup_router(vec![target()]).unwrap(),
            get(&format!("{base}/people?query=Ada"), ""),
        )
        .await;
        assert_eq!(code, 503);
        assert_eq!(
            body["error"]["code"],
            "PEOPLE_PAYROLL_WORKER_STARTUP_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn without_people_router_leaves_people_branch_absent() {
        let base = "/api/v1/holdings/acme/people/project-worker-startup";
        let (code, _) = serve(
            super::project_worker_startup_router_without_people(vec![target()]).unwrap(),
            get(&format!("{base}/people?query=Ada"), ""),
        )
        .await;
        assert_eq!(code, 404);
    }

    #[test]
    fn empty_and_duplicate_targets_fail_closed() {
        assert!(super::project_worker_startup_router(vec![]).is_err());
        let duplicate = |target: ProjectWorkerStartupTarget| ProjectWorkerStartupTarget {
            host: target.host,
            holding_slug: target.holding_slug,
            origin: target.origin,
            ports: target.ports,
            people: target.people,
        };
        assert!(super::project_worker_startup_router(vec![duplicate(target()), target()]).is_err());
    }

    fn pg_pool() -> DatabasePool {
        erpx_platform_runtime_server::public::postgres::connect_pool_lazy(
            &erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
                "postgres://127.0.0.1:1/erpx",
            )
            .unwrap(),
            erpx_platform_runtime_server::public::postgres::PoolLimits::default(),
        )
        .unwrap()
    }

    fn pg_target(host: &str) -> ProjectWorkerStartupPgTarget {
        ProjectWorkerStartupPgTarget {
            host: host.into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
            pool: pg_pool(),
            control_pool: pg_pool(),
            catalogue: erpx_commercial_server::public::purchases::current_package_catalogue()
                .unwrap(),
            holding_id: "holding-1".into(),
        }
    }

    fn pg_router() -> Router {
        super::project_worker_startup_router_for_holdings_without_people(vec![pg_target(
            "acme.test",
        )])
        .unwrap()
    }

    #[tokio::test]
    async fn pg_routers_reject_empty_and_duplicate_targets() {
        assert!(
            super::project_worker_startup_router_for_holdings_without_people(vec![]).is_err()
        );
        assert!(
            super::project_worker_startup_router_for_holdings(vec![
                pg_target("acme.test"),
                pg_target("acme.test"),
            ])
            .is_err()
        );
        assert!(
            super::project_worker_startup_router_for_holdings(vec![pg_target("acme.test")]).is_ok()
        );
    }

    #[tokio::test]
    async fn pg_router_without_people_binds_exact_holding_only() {
        let base = "/api/v1/holdings/acme/people/project-worker-startup";
        let wrong_host = format!(
            "GET {base} HTTP/1.1\r\nHost: other.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nConnection: close\r\n\r\n"
        );
        let (code, _) = serve(pg_router(), wrong_host).await;
        assert_eq!(code, 404);
        let (code, _) = serve(pg_router(), get(&format!("{base}/people?query=Ada"), "")).await;
        assert_eq!(code, 404);
    }

    #[tokio::test]
    async fn pg_with_authority_routers_bind_authority_and_reject_other_tenants() {
        let authority = || Arc::new(HeaderAuthority) as Arc<dyn WorkerStartupAuthority>;
        assert!(super::project_worker_startup_router_for_holdings_with_authority(vec![]).is_err());
        assert!(
            super::project_worker_startup_router_for_holdings_without_people_with_authority(vec![
                (pg_target("acme.test"), authority()),
                (pg_target("acme.test"), authority()),
            ])
            .is_err()
        );
        let router = super::project_worker_startup_router_for_holdings_with_authority(vec![(
            pg_target("acme.test"),
            authority(),
        )])
        .unwrap();
        let base = "/api/v1/holdings/acme/people/project-worker-startup";
        let (code, body) = serve(
            router,
            format!("GET {base} HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
        let router = super::project_worker_startup_router_for_holdings_with_authority(vec![(
            pg_target("acme.test"),
            authority(),
        )])
        .unwrap();
        let (code, _) = serve(
            router,
            format!(
                "GET {base} HTTP/1.1\r\nHost: other.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(code, 404);
    }
}
