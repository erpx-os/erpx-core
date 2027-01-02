#![allow(dead_code)]
#[path = "../../support/rust-effective-authority.rs"]
mod auth;
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use auth::{NOW, setup_with_permissions};
use axum::http::HeaderMap;
use erpx_admin_product_ui::{AdminError, AdminPort, HttpAdminPort, RunMigrationDraft};
use erpx_client::{Transport, TransportResponse};
use erpx_platform_administration_server::public::platform_operations::{
    PlatformHoldingDatabase, PlatformHoldingIdentity, PgPlatformAdministration,
    platform_router, PlatformHttpTarget,
};
use erpx_platform_composition::http_scope::BusinessScopeSlugs;
use erpx_platform_composition::platform_administration::{
    PlatformAdministrationBackend, PlatformAdministrationConfiguration,
    PlatformAdministrationConfigurationInput, PlatformAdministrationService,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, HoldingId};
use sqlx::Row;
use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

struct NoScopes;

impl BusinessScopeSlugs for NoScopes {
    fn slugs(
        &self,
        _headers: &HeaderMap,
    ) -> Result<(Option<String>, Option<String>), BusinessError> {
        Ok((None, None))
    }
}

fn holding_identity(id: &str, slug: &str) -> PlatformHoldingIdentity {
    PlatformHoldingIdentity {
        id: id.into(),
        slug: slug.into(),
        display_name: format!("Holding {slug}"),
    }
}

async fn count(pool: &DatabasePool, query: &'static str) -> i64 {
    sqlx::query_scalar(query).fetch_one(pool.raw()).await.unwrap()
}

struct TcpTransport {
    addr: std::net::SocketAddr,
    phase: Arc<AtomicU8>,
}

fn phase_name(phase: u8) -> &'static str {
    match phase {
        1 => "connect",
        2 => "write",
        3 => "read",
        4 => "parse",
        5 => "setup",
        _ => "setup",
    }
}

fn kind_name(error: &std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::TimedOut => "timed_out",
        std::io::ErrorKind::WouldBlock => "would_block",
        _ => "other",
    }
}

const IO_TIMEOUT: Duration = Duration::from_secs(120);

fn remaining(deadline: Instant, phase: &AtomicU8) -> Result<Duration, String> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|value| !value.is_zero())
        .ok_or_else(|| {
            format!(
                "dioxus transport failed phase={} kind=timed_out",
                phase_name(phase.load(Ordering::SeqCst))
            )
        })
}

fn phase_error(phase: &AtomicU8, error: &std::io::Error) -> String {
    format!(
        "dioxus transport failed phase={} kind={}",
        phase_name(phase.load(Ordering::SeqCst)),
        kind_name(error)
    )
}

fn exchange_raw(
    addr: std::net::SocketAddr,
    url: &str,
    headers: &[(String, String)],
    body: &str,
    phase: &Arc<AtomicU8>,
) -> Result<TransportResponse, String> {
    let after_scheme = url.splitn(2, "://").nth(1).unwrap_or(url);
    let path = after_scheme
        .find('/')
        .map(|index| &after_scheme[index..])
        .unwrap_or("/");
    let mut rendered_headers = String::new();
    for (name, value) in headers {
        rendered_headers.push_str(&format!("{name}: {value}\r\n"));
    }
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\n{rendered_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let deadline = Instant::now() + IO_TIMEOUT;
    phase.store(1, Ordering::SeqCst);
    let mut stream = std::net::TcpStream::connect_timeout(&addr, remaining(deadline, phase)?)
        .map_err(|error| phase_error(phase, &error))?;
    phase.store(5, Ordering::SeqCst);
    stream
        .set_read_timeout(Some(IO_TIMEOUT))
        .map_err(|error| phase_error(phase, &error))?;
    stream
        .set_write_timeout(Some(IO_TIMEOUT))
        .map_err(|error| phase_error(phase, &error))?;
    phase.store(2, Ordering::SeqCst);
    let mut written = 0;
    while written < request.len() {
        stream
            .set_write_timeout(Some(remaining(deadline, phase)?))
            .map_err(|error| phase_error(phase, &error))?;
        match stream.write(&request.as_bytes()[written..]) {
            Ok(0) => {
                return Err(phase_error(
                    phase,
                    &std::io::Error::from(std::io::ErrorKind::WriteZero),
                ));
            }
            Ok(count) => written += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(phase_error(phase, &error)),
        }
    }
    phase.store(3, Ordering::SeqCst);
    let mut bytes = Vec::new();
    loop {
        stream
            .set_read_timeout(Some(remaining(deadline, phase)?))
            .map_err(|error| phase_error(phase, &error))?;
        let mut chunk = [0u8; 8192];
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => bytes.extend_from_slice(&chunk[..count]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(phase_error(phase, &error)),
        }
    }
    phase.store(4, Ordering::SeqCst);
    let text = String::from_utf8_lossy(&bytes);
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| "typed device-proof migration response status missing".to_owned())?;
    let response_body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
    Ok(TransportResponse {
        status,
        body: response_body,
    })
}

impl TcpTransport {
    fn post_blocking(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        let addr = self.addr;
        let phase = self.phase.clone();
        let task_phase = phase.clone();
        let url = url.to_owned();
        let headers = headers.to_owned();
        let body = body.to_owned();
        let handle = tokio::runtime::Handle::current();
        let joined = tokio::task::block_in_place(|| {
            handle.block_on(tokio::task::spawn_blocking(move || {
                exchange_raw(addr, &url, &headers, &body, &task_phase)
            }))
        });
        joined.map_err(|_| {
            format!(
                "dioxus transport failed phase={}",
                phase_name(phase.load(Ordering::SeqCst))
            )
        })?
    }
}

impl Transport for TcpTransport {
    fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
        Err("typed device-proof migration caller uses post only".into())
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.post_blocking(url, headers, body)
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("typed device-proof migration caller uses post only".into())
    }
}

fn auth_headers(assignment: &str) -> Vec<(String, String)> {
    vec![
        (
            "cookie".to_owned(),
            format!("__Host-erpx-product={}", "a".repeat(64)),
        ),
        (
            "x-erpx-platform-assignment".to_owned(),
            assignment.to_owned(),
        ),
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn typed_dioxus_device_proof_migration_persists_replays_refuses_auditor_and_cross_holding_over_postgres() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            fixture::with_database(2, move |other| async move {
            let (authorizer, clock) = setup_with_permissions(
                &control,
                &holding,
                &["manage_erpx.access", "module.platform_administration.read"],
            )
            .await;
            sqlx::query("UPDATE assignments SET modules_json='[\"platform_administration\"]' WHERE id='grant'")
                .execute(holding.raw())
                .await
                .unwrap();
            for (id, role) in [
                ("platform-admin-fixture", "platform_admin"),
                ("platform-auditor-fixture", "platform_auditor"),
            ] {
                sqlx::query(
                    "INSERT INTO platform_assignments(id,user_id,role,modules_json,valid_from,valid_until,version) VALUES($1,'user',$2,'[]',$3,$4,1)",
                )
                .bind(id)
                .bind(role)
                .bind(NOW - 1000)
                .bind(NOW + 3_600_000)
                .execute(control.raw())
                .await
                .unwrap();
            }
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
            let files = load_migrations(&root, MigrationTrack::HoldingWrite)
                .await
                .unwrap();
            migrate_database(&other, MigrationTrack::HoldingWrite, &files)
                .await
                .unwrap();
            let store = Arc::new(
                PgPlatformAdministration::new(
                    control.clone(),
                    vec![
                        PlatformHoldingDatabase {
                            identity: holding_identity("h001", "acme"),
                            pool: holding.clone(),
                        },
                        PlatformHoldingDatabase {
                            identity: holding_identity("h002", "northstar"),
                            pool: other.clone(),
                        },
                    ],
                    files,
                )
                .unwrap(),
            );
            let service = Arc::new(PlatformAdministrationService::new(
                authorizer,
                PlatformAdministrationConfiguration::new(PlatformAdministrationConfigurationInput {
                    holding: HoldingId::new("h001").unwrap(),
                    holding_slug: "acme".into(),
                    company: CompanyId::new("company").unwrap(),
                    store,
                    slots: vec![],
                    holdings: vec![holding_identity("h001", "acme")],
                    control: control.clone(),
                    executive: None,
                }),
                clock,
            ));
            let backend = Arc::new(PlatformAdministrationBackend::new(
                Arc::new(auth::policy()),
                Arc::new(NoScopes),
                service,
            ));
            let router = platform_router(vec![PlatformHttpTarget {
                host: "acme.example.test".into(),
                origin: "https://acme.example.test".into(),
                backend,
            }])
            .unwrap();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let _ =
                    erpx_platform_runtime_server::public::http_support::serve(listener, router)
                        .await;
            });
            let base = format!("http://{addr}");
            let admin_port = HttpAdminPort::new(
                base.clone(),
                "acme",
                auth_headers("platform-admin-fixture"),
                TcpTransport {
                    addr,
                    phase: Arc::new(AtomicU8::new(0)),
                },
            );
            let auditor_port = HttpAdminPort::new(
                base,
                "acme",
                auth_headers("platform-auditor-fixture"),
                TcpTransport {
                    addr,
                    phase: Arc::new(AtomicU8::new(0)),
                },
            );
            let draft = RunMigrationDraft {
                holding_id: "h001".into(),
                reason: "Apply the reviewed release schema before enabling the next workflow."
                    .into(),
            };
            let before = count(&holding, "SELECT count(*)::bigint FROM erpx_migrations").await;
            let other_before = count(&other, "SELECT count(*)::bigint FROM erpx_migrations").await;
            assert!(before > 0);
            assert!(other_before > 0);
            let first = admin_port
                .run_holding_migration(&draft, "platform-typed-device-migration-41")
                .await
                .unwrap();
            assert_eq!(first.holding_id, "h001");
            assert_eq!(first.track, "holding-write");
            assert_eq!(first.status, "succeeded");
            assert_eq!(first.applied_before, before);
            assert_eq!(first.applied_after, before);
            assert!(first.pending.is_empty());
            assert!(first.run_id.starts_with("platform-migration-"));

            let receipt = sqlx::query(
                "SELECT status,holding_id,error,result_json,requested_by,assignment_id FROM platform_migration_runs WHERE idempotency_key='platform-typed-device-migration-41'",
            )
            .fetch_one(control.raw())
            .await
            .unwrap();
            assert_eq!(receipt.get::<String, _>("status"), "succeeded");
            assert_eq!(receipt.get::<String, _>("holding_id"), "h001");
            assert_eq!(receipt.get::<Option<String>, _>("error"), None);
            assert_eq!(receipt.get::<String, _>("requested_by"), "user");
            assert_eq!(
                receipt.get::<String, _>("assignment_id"),
                "platform-admin-fixture"
            );
            let retained: serde_json::Value =
                serde_json::from_str(&receipt.get::<String, _>("result_json")).unwrap();
            assert_eq!(retained["runId"], first.run_id);

            let replay = admin_port
                .run_holding_migration(&draft, "platform-typed-device-migration-41")
                .await
                .unwrap();
            assert_eq!(first, replay);
            assert_eq!(
                count(
                    &control,
                    "SELECT count(*)::bigint FROM platform_migration_runs WHERE idempotency_key='platform-typed-device-migration-41'"
                )
                .await,
                1
            );
            assert_eq!(
                count(&holding, "SELECT count(*)::bigint FROM erpx_migrations").await,
                before
            );

            let denied = auditor_port
                .run_holding_migration(&draft, "platform-typed-device-migration-42")
                .await
                .expect_err("auditor typed device-proof migration must be refused");
            assert!(
                matches!(denied, AdminError::Forbidden),
                "{denied:?}"
            );
            assert_eq!(
                count(
                    &control,
                    "SELECT count(*)::bigint FROM platform_migration_runs WHERE idempotency_key='platform-typed-device-migration-42'"
                )
                .await,
                0
            );
            let denied_replay = auditor_port
                .run_holding_migration(&draft, "platform-typed-device-migration-41")
                .await
                .expect_err("auditor typed device-proof replay must be refused");
            assert!(
                matches!(denied_replay, AdminError::Forbidden),
                "{denied_replay:?}"
            );
            assert_eq!(
                count(
                    &control,
                    "SELECT count(*)::bigint FROM platform_migration_runs WHERE idempotency_key='platform-typed-device-migration-41'"
                )
                .await,
                1
            );
            assert_eq!(
                count(&holding, "SELECT count(*)::bigint FROM erpx_migrations").await,
                before
            );
            let cross = RunMigrationDraft {
                holding_id: "h002".into(),
                reason: "Apply the reviewed release schema before enabling the next workflow."
                    .into(),
            };
            for _ in 0..2 {
                let denied_cross = admin_port
                    .run_holding_migration(&cross, "platform-typed-device-cross-tenant-43")
                    .await
                    .expect_err("acme admin port must refuse a cross-holding draft");
                assert!(
                    matches!(denied_cross, AdminError::NotFound),
                    "{denied_cross:?}"
                );
                assert_eq!(
                    count(
                        &control,
                        "SELECT count(*)::bigint FROM platform_migration_runs WHERE idempotency_key='platform-typed-device-cross-tenant-43'"
                    )
                    .await,
                    0
                );
                assert_eq!(
                    count(
                        &control,
                        "SELECT count(*)::bigint FROM platform_migration_runs WHERE holding_id='h002'"
                    )
                    .await,
                    0
                );
                assert_eq!(
                    count(&control, "SELECT count(*)::bigint FROM platform_migration_runs")
                        .await,
                    1
                );
                assert_eq!(
                    count(&other, "SELECT count(*)::bigint FROM erpx_migrations").await,
                    other_before
                );
                assert_eq!(
                    count(&holding, "SELECT count(*)::bigint FROM erpx_migrations").await,
                    before
                );
            }
            server.abort();
            })
            .await;
        })
        .await;
    })
    .await;
}

