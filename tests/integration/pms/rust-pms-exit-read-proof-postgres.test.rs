use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pms_server::public::front_desk::{
    PgPmsFrontDeskRead, PmsFrontDeskSelection, lock_front_desk_sources, pms_front_desk,
};
use erpx_pms_server::public::room_board::{
    PgPmsBoardRead, PmsBoardActor, PmsBoardEntitlement, PmsBoardEntitlementPort, PmsBoardFuture,
    PmsBoardSection, PmsBoardSelection, PmsStaff, PmsStaffDirectory, PmsWorkspace,
    lock_room_board_sources, pms_room_board,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: i64 = 1_800_000_000_000;

fn denied<T>(result: Result<T, PgTransactionError<BusinessError>>, code: &str, kind: FailureKind) {
    match result {
        Err(PgTransactionError::Business(error)) => {
            assert_eq!(error.code, code);
            assert_eq!(error.kind, kind);
        }
        Err(PgTransactionError::Persistence(error)) => {
            panic!("expected business {code}, got {error:?}")
        }
        Ok(_) => panic!("expected business {code}"),
    }
}

fn actor(company: &str, branch: Option<&str>, perms: &[&str]) -> PmsBoardActor {
    PmsBoardActor {
        user_id: "user".into(),
        company_id: company.into(),
        branch_id: branch.map(ToOwned::to_owned),
        department_id: None,
        permissions: perms.iter().map(|v| (*v).to_owned()).collect(),
        modules: vec!["pms".into()],
        expires_at: NOW + 600_000,
    }
}

fn board_actor() -> PmsBoardActor {
    actor("company", Some("north"), &["pms.read", "pms.housekeeping"])
}

fn desk_actor() -> PmsBoardActor {
    actor(
        "company",
        Some("north"),
        &["pms.read", "pms.frontdesk", "pms.cashier"],
    )
}

#[derive(Clone, Copy)]
struct Pkgs {
    enforced: bool,
    allowed: bool,
}

impl PmsBoardEntitlementPort for Pkgs {
    type Error = BusinessError;
    fn entitlement<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsBoardEntitlement, Self::Error> {
        Box::pin(async move {
            Ok(PmsBoardEntitlement {
                enforced: self.enforced,
                history_allowed: self.allowed,
            })
        })
    }
}

struct Staff;

impl PmsStaffDirectory for Staff {
    type Error = BusinessError;
    fn staff<'a>(
        &'a mut self,
        _company_id: &'a str,
        _branch_id: Option<&'a str>,
    ) -> PmsBoardFuture<'a, Vec<PmsStaff>, Self::Error> {
        Box::pin(async {
            Ok(vec![PmsStaff {
                id: "staff-1".into(),
                name: "Synthetic Worker".into(),
            }])
        })
    }
}

async fn migrate(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

fn config() -> String {
    serde_json::json!({
        "country": "TH",
        "currency": "THB",
        "minorUnit": 2,
        "timezone": "Asia/Bangkok",
        "checkIn": "14:00",
        "checkOut": "12:00",
        "cancellationPolicy": "",
        "chartId": "chart",
        "accounts": {
            "cash": "cash", "bank": "bank", "edc": "edc", "receivable": "receivable",
            "advance": "advance", "deposit": "deposit", "revenue": "revenue",
            "service": "service", "tax": "tax", "prepaidTax": "prepaidTax",
            "inventory": "inventory", "consumption": "consumption",
            "commission": "commission", "cashDifference": "cashDifference"
        },
        "taxBps": 700,
        "serviceBps": 1000,
        "taxInclusive": false,
        "advanceTax": true,
        "preparedBy": "maker",
        "approvedBy": "reviewer",
        "revision": 1
    })
    .to_string()
}

async fn property(pool: &DatabasePool, id: &str, company: &str, branch: &str, name: &str) {
    sqlx::query(
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES($1,$2,$3,$4,'2026-11-04','open',$5,1,'maker',1)",
    )
    .bind(id)
    .bind(company)
    .bind(branch)
    .bind(name)
    .bind(config())
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn record(
    pool: &DatabasePool,
    property_id: &str,
    id: &str,
    kind: &str,
    data: serde_json::Value,
) {
    sqlx::query(
        "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES($1,$2,$3,$4,1,1)",
    )
    .bind(id)
    .bind(property_id)
    .bind(kind)
    .bind(data.to_string())
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed(pool: &DatabasePool) {
    property(pool, "property-1", "company", "north", "Riverside").await;
    property(pool, "property-2", "company", "south", "South Hotel").await;
    property(pool, "property-x", "other", "other", "Foreign Hotel").await;
    record(
        pool,
        "property-1",
        "type-1",
        "room_type",
        serde_json::json!({"name":"Deluxe","capacity":2,"amenities":""}),
    )
    .await;
    record(
        pool,
        "property-1",
        "rate-1",
        "rate",
        serde_json::json!({"name":"Rack","typeId":"type-1","active":true}),
    )
    .await;
    for (id, number, cleanliness, active, dnd) in [
        ("room-1", "101", "dirty", true, true),
        ("room-2", "102", "clean", true, false),
        ("room-3", "103", "inspected", false, false),
    ] {
        record(pool, "property-1", id, "room", serde_json::json!({"number":number,"typeId":"type-1","building":"Main","floor":"1","active":active,"cleanliness":cleanliness,"dnd":dnd,"observedOccupied":null})).await;
    }
    record(pool, "property-1", "task-1", "task", serde_json::json!({"roomId":"room-1","stayId":"stay-inhouse","type":"departure","date":"2026-11-04","assigneeId":"staff-1","priority":"urgent","state":"pending","checklist":["Clean"],"checked":[],"notes":"","completedBy":"","inspectedBy":""})).await;
    record(pool, "property-1", "block-1", "block", serde_json::json!({"name":"Maintenance","typeId":"type-1","roomId":"room-1","from":"2026-11-04","to":"2026-11-05","quantity":1,"releaseDate":"","state":"active","kind":"maintenance","pickedStayIds":[]})).await;
    for (gid, name) in [
        ("guest-1", "Arrival Guest"),
        ("guest-2", "In House Guest"),
        ("guest-3", "Departure Guest"),
    ] {
        record(pool, "property-1", gid, "guest", serde_json::json!({"name":name,"email":"","phone":"","nationality":"","documentRef":"","notes":""})).await;
    }
    for (rid, num, gid) in [
        ("reservation-1", "R-1", "guest-1"),
        ("reservation-2", "R-2", "guest-2"),
        ("reservation-3", "R-3", "guest-3"),
    ] {
        record(pool, "property-1", rid, "reservation", serde_json::json!({"number":num,"guestId":gid,"source":"direct","externalRef":"","groupName":"","notes":"","state":"confirmed","createdBy":"maker"})).await;
    }
    for (aid, gid, rid, due) in [
        ("account-1", "guest-1", "reservation-1", 117),
        ("account-2", "guest-2", "reservation-2", 200),
        ("account-3", "guest-3", "reservation-3", 300),
    ] {
        record(pool, "property-1", aid, "guest_account", serde_json::json!({"name":"Synthetic Guest","guestId":gid,"reservationId":rid,"partyId":"","state":"open","due":due,"advance":0,"advanceTax":0,"deposit":0})).await;
    }
    let stay = |reservation_id: &str,
                guest_id: &str,
                account_id: &str,
                room_id: &str,
                arrival: &str,
                departure: &str,
                state: &str| {
        serde_json::json!({"reservationId":reservation_id,"guestId":guest_id,"typeId":"type-1","rateId":"rate-1","roomId":room_id,"arrival":arrival,"departure":departure,"adults":2,"state":state,"guestAccountId":account_id,"prices":[{"date":arrival,"net":100,"service":10,"tax":7,"total":117}],"segments":[{"roomId":room_id,"from":arrival,"to":departure}]})
    };
    record(
        pool,
        "property-1",
        "stay-arrival",
        "stay",
        stay(
            "reservation-1",
            "guest-1",
            "account-1",
            "room-1",
            "2026-11-04",
            "2026-11-06",
            "reserved",
        ),
    )
    .await;
    record(
        pool,
        "property-1",
        "stay-inhouse",
        "stay",
        stay(
            "reservation-2",
            "guest-2",
            "account-2",
            "room-2",
            "2026-11-02",
            "2026-11-04",
            "in_house",
        ),
    )
    .await;
    record(
        pool,
        "property-1",
        "stay-overdue",
        "stay",
        stay(
            "reservation-3",
            "guest-3",
            "account-3",
            "room-3",
            "2026-11-01",
            "2026-11-04",
            "in_house",
        ),
    )
    .await;
    record(pool, "property-1", "stay-outside", "stay", serde_json::json!({"reservationId":"reservation-1","guestId":"guest-1","typeId":"type-1","rateId":"rate-1","roomId":"room-1","arrival":"2026-01-01","departure":"2026-01-02","adults":1,"state":"checked_out","guestAccountId":"account-1","prices":[],"segments":[]})).await;
    record(pool, "property-2", "stay-south", "stay", serde_json::json!({"reservationId":"","guestId":"","typeId":"","rateId":"","roomId":"","arrival":"2026-11-04","departure":"2026-11-05","adults":1,"state":"reserved","guestAccountId":"","prices":[],"segments":[]})).await;
    record(pool, "property-2", "foreign-room", "room", serde_json::json!({"number":"201","typeId":"type-1","building":"South","floor":"1","active":true,"cleanliness":"dirty","dnd":false})).await;
    record(pool, "property-x", "foreign-stay", "stay", serde_json::json!({"reservationId":"","guestId":"","typeId":"","rateId":"","roomId":"","arrival":"2026-11-04","departure":"2026-11-05","adults":1,"state":"reserved","guestAccountId":"","prices":[],"segments":[]})).await;
    for (doc, account_id) in [("document-1", "account-1"), ("document-2", "account-2")] {
        sqlx::query("INSERT INTO pms_documents(id,property_id,guest_account_id,kind,snapshot_json,created_at) VALUES($1,'property-1',$2,'receipt','{}',1)")
            .bind(doc)
            .bind(account_id)
            .execute(pool.raw())
            .await
            .unwrap();
    }
}

fn with_database<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    sqlx::test_block_on(async move {
        let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
            .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert!(
            matches!(admin_options.get_port(), 5432 | 49152),
            "only the shared or ERPX macOS development PostgreSQL port is authorized"
        );
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let mut admin = PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_DATABASE.fetch_add(1, Ordering::SeqCst)
        );
        let name = format!("erpx_dev_rust_pmsexit_{token}");
        let lease = format!("erpx-rust-pms-exit-test:{token}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        test(pool.clone()).await;
        pool.close().await;
        let ownership = sqlx::query(
            "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1",
        )
        .bind(&name)
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
        assert_eq!(ownership.get::<String, _>("lease"), lease);
        for attempt in 0..30 {
            match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut admin)
                .await
            {
                Ok(_) => break,
                Err(error)
                    if error.as_database_error().and_then(|e| e.code()).as_deref()
                        == Some("55006")
                        && attempt < 29 =>
                {
                    std::thread::sleep(Duration::from_millis(100))
                }
                Err(error) => panic!(
                    "owned test database cleanup failed (SQLSTATE {:?})",
                    error.as_database_error().and_then(|e| e.code())
                ),
            }
        }
    });
}

async fn rooms(
    pool: &DatabasePool,
    who: PmsBoardActor,
    pkgs: Pkgs,
    sel: PmsBoardSelection,
) -> Result<PmsWorkspace, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let who = who.clone();
            let sel = sel.clone();
            let mut pkgs = pkgs;
            Box::pin(async move {
                lock_room_board_sources(connection).await?;
                let mut repo = PgPmsBoardRead::new(connection);
                let mut staff = Staff;
                pms_room_board(&who, &sel, &mut repo, &mut staff, &mut pkgs, NOW).await
            })
        })
        .await
}

fn ok_pkgs() -> Pkgs {
    Pkgs {
        enforced: true,
        allowed: true,
    }
}

async fn desk(
    pool: &DatabasePool,
    who: PmsBoardActor,
    pkgs: Pkgs,
    sel: PmsFrontDeskSelection,
) -> Result<PmsWorkspace, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let who = who.clone();
            let sel = sel.clone();
            let mut pkgs = pkgs;
            Box::pin(async move {
                lock_front_desk_sources(connection).await?;
                let mut repo = PgPmsFrontDeskRead::new(connection);
                pms_front_desk(&who, &sel, &mut repo, &mut pkgs, NOW).await
            })
        })
        .await
}

fn room_sel(property_id: Option<&str>) -> PmsBoardSelection {
    PmsBoardSelection {
        section: PmsBoardSection::Rooms,
        property_id: property_id.map(ToOwned::to_owned),
        ..PmsBoardSelection::default()
    }
}

fn desk_sel(status: &str) -> PmsFrontDeskSelection {
    PmsFrontDeskSelection {
        property_id: Some("property-1".into()),
        status: status.into(),
        ..PmsFrontDeskSelection::default()
    }
}

fn ids(ws: &PmsWorkspace) -> Vec<String> {
    ws.snapshot
        .as_ref()
        .and_then(|s| s.list_meta.as_ref())
        .map(|m| m.ids.clone())
        .unwrap_or_default()
}

fn selected(ws: &PmsWorkspace) -> Option<String> {
    ws.snapshot
        .as_ref()
        .and_then(|s| s.list_meta.as_ref())
        .and_then(|m| m.selected_id.clone())
}

fn expired(mut who: PmsBoardActor) -> PmsBoardActor {
    who.expires_at = NOW;
    who
}

#[test]
fn rooms_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let first = rooms(
                &pool,
                board_actor(),
                ok_pkgs(),
                room_sel(Some("property-1")),
            )
            .await
            .unwrap();
            let snap = first.snapshot.as_ref().unwrap();
            assert_eq!(snap.property.id, "property-1");
            assert_eq!(snap.property.name, "Riverside");
            assert_eq!(snap.property.company_id, "company");
            let meta = snap.list_meta.as_ref().unwrap();
            assert_eq!(meta.section, "rooms");
            assert_eq!(meta.kind, "room");
            assert_eq!(meta.ids, ["room-1", "room-2", "room-3"]);
            assert_eq!(meta.selected_id, None);
            let sum = meta.room_summary.as_ref().unwrap();
            assert_eq!(
                (
                    sum.total,
                    sum.active,
                    sum.dirty,
                    sum.clean,
                    sum.inspected,
                    sum.dnd,
                    sum.occupied
                ),
                (3, 2, 1, 1, 1, 1, 2)
            );
            let kinds: std::collections::BTreeSet<&str> =
                snap.records.iter().map(|r| r.kind.as_str()).collect();
            for kind in ["room", "room_type", "stay", "task", "block"] {
                assert!(kinds.contains(kind), "missing {kind}");
            }
            assert!(!kinds.contains("rate"));
            assert!(!kinds.contains("guest"));
            assert_eq!(first.properties.len(), 1);
            assert_eq!(first.properties[0].id, "property-1");
            for foreign_id in ["stay-south", "foreign-room", "foreign-stay"] {
                assert!(!snap.records.iter().any(|r| r.id == foreign_id));
            }
            assert_eq!(first.staff.len(), 1);
            assert_eq!(first.staff[0].id, "staff-1");
            let reread = rooms(
                &pool,
                board_actor(),
                ok_pkgs(),
                room_sel(Some("property-1")),
            )
            .await
            .unwrap();
            assert_eq!(
                serde_json::to_value(&reread).unwrap(),
                serde_json::to_value(&first).unwrap()
            );
            let mut picked = room_sel(Some("property-1"));
            picked.selected_id = Some("room-2".into());
            let picked = rooms(&pool, board_actor(), ok_pkgs(), picked)
                .await
                .unwrap();
            assert_eq!(selected(&picked).as_deref(), Some("room-2"));
            assert!(
                picked
                    .snapshot
                    .as_ref()
                    .unwrap()
                    .records
                    .iter()
                    .any(|r| r.id == "room-2")
            );
            let mut missing = room_sel(Some("property-1"));
            missing.selected_id = Some("room-missing".into());
            let missing = rooms(&pool, board_actor(), ok_pkgs(), missing)
                .await
                .unwrap();
            assert_eq!(selected(&missing), None);
            assert_eq!(ids(&missing), ["room-1", "room-2", "room-3"]);
            let mut foreign_pick = room_sel(Some("property-1"));
            foreign_pick.selected_id = Some("foreign-room".into());
            let foreign_pick = rooms(&pool, board_actor(), ok_pkgs(), foreign_pick)
                .await
                .unwrap();
            assert_eq!(selected(&foreign_pick), None);
            assert!(
                !foreign_pick
                    .snapshot
                    .as_ref()
                    .unwrap()
                    .records
                    .iter()
                    .any(|r| r.id == "foreign-room")
            );
            let mut dirty = room_sel(Some("property-1"));
            dirty.status = "dirty".into();
            assert_eq!(
                ids(&rooms(&pool, board_actor(), ok_pkgs(), dirty).await.unwrap()),
                ["room-1"]
            );
            let mut hk = room_sel(Some("property-1"));
            hk.section = PmsBoardSection::Housekeeping;
            let hk_actor = actor("company", Some("north"), &["pms.read", "pms.inspect"]);
            let hk_ws = rooms(&pool, hk_actor.clone(), ok_pkgs(), hk).await.unwrap();
            assert_eq!(
                hk_ws
                    .snapshot
                    .as_ref()
                    .unwrap()
                    .list_meta
                    .as_ref()
                    .unwrap()
                    .section,
                "housekeeping"
            );
            denied(
                rooms(&pool, hk_actor, ok_pkgs(), room_sel(Some("property-1"))).await,
                "PMS_HOUSEKEEPING_REQUIRED",
                FailureKind::Forbidden,
            );
            denied(
                rooms(
                    &pool,
                    actor("company", Some("north"), &[]),
                    ok_pkgs(),
                    room_sel(Some("property-1")),
                )
                .await,
                "PERMISSION_REQUIRED",
                FailureKind::Forbidden,
            );
            let mut no_mod = board_actor();
            no_mod.modules = vec!["finance".into()];
            denied(
                rooms(&pool, no_mod, ok_pkgs(), room_sel(Some("property-1"))).await,
                "MODULE_FORBIDDEN",
                FailureKind::Forbidden,
            );
            let mut dept = board_actor();
            dept.department_id = Some("dept".into());
            denied(
                rooms(&pool, dept, ok_pkgs(), room_sel(Some("property-1"))).await,
                "PMS_BRANCH_REQUIRED",
                FailureKind::Forbidden,
            );
            denied(
                rooms(
                    &pool,
                    expired(board_actor()),
                    ok_pkgs(),
                    room_sel(Some("property-1")),
                )
                .await,
                "WORK_CONTEXT_CHANGED",
                FailureKind::Conflict,
            );
            denied(
                rooms(
                    &pool,
                    board_actor(),
                    Pkgs {
                        enforced: true,
                        allowed: false,
                    },
                    room_sel(Some("property-1")),
                )
                .await,
                "PACKAGE_REQUIRED",
                FailureKind::Forbidden,
            );
            let mut bogus = room_sel(Some("property-1"));
            bogus.status = "bogus".into();
            denied(
                rooms(&pool, board_actor(), ok_pkgs(), bogus).await,
                "PMS_BOARD_REQUEST_INVALID",
                FailureKind::InvalidInput,
            );
            denied(
                rooms(&pool, board_actor(), ok_pkgs(), room_sel(Some("missing"))).await,
                "PMS_NOT_FOUND",
                FailureKind::NotFound,
            );
            denied(
                rooms(
                    &pool,
                    board_actor(),
                    ok_pkgs(),
                    room_sel(Some("property-2")),
                )
                .await,
                "PMS_NOT_FOUND",
                FailureKind::NotFound,
            );
            denied(
                rooms(
                    &pool,
                    actor("other", Some("other"), &["pms.read", "pms.housekeeping"]),
                    ok_pkgs(),
                    room_sel(Some("property-1")),
                )
                .await,
                "PMS_NOT_FOUND",
                FailureKind::NotFound,
            );
            let foreign = rooms(
                &pool,
                actor("other", Some("other"), &["pms.read", "pms.housekeeping"]),
                ok_pkgs(),
                room_sel(Some("property-x")),
            )
            .await
            .unwrap();
            assert_eq!(foreign.snapshot.as_ref().unwrap().property.id, "property-x");
            assert_eq!(foreign.properties.len(), 1);
            assert_eq!(foreign.properties[0].id, "property-x");
            assert!(foreign.snapshot.as_ref().unwrap().records.is_empty());
            assert!(ids(&foreign).is_empty());
            let ghost = rooms(
                &pool,
                actor("ghost", Some("ghost"), &["pms.read", "pms.housekeeping"]),
                ok_pkgs(),
                room_sel(None),
            )
            .await
            .unwrap();
            assert!(ghost.snapshot.is_none());
            assert!(ghost.properties.is_empty());
            sqlx::query("UPDATE pms_properties SET name='Riverside Renamed' WHERE id='property-1'")
                .execute(pool.raw())
                .await
                .unwrap();
            sqlx::query("UPDATE pms_records SET data_json=replace(data_json,'\"number\":\"101\"','\"number\":\"101R\"'),updated_at=2 WHERE id='room-1'")
                .execute(pool.raw())
                .await
                .unwrap();
            let renamed = rooms(
                &pool,
                board_actor(),
                ok_pkgs(),
                room_sel(Some("property-1")),
            )
            .await
            .unwrap();
            assert_eq!(
                renamed.snapshot.as_ref().unwrap().property.name,
                "Riverside Renamed"
            );
            assert_eq!(ids(&renamed), ["room-1", "room-2", "room-3"]);
            let mut search = room_sel(Some("property-1"));
            search.q = "101R".into();
            assert_eq!(
                ids(&rooms(&pool, board_actor(), ok_pkgs(), search)
                    .await
                    .unwrap()),
                ["room-1"]
            );
        })
    });
}

#[test]
fn front_desk_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let first = desk(&pool, desk_actor(), ok_pkgs(), desk_sel("arrivals"))
                .await
                .unwrap();
            let snap = first.snapshot.as_ref().unwrap();
            let meta = snap.list_meta.as_ref().unwrap();
            assert_eq!(meta.section, "front-desk");
            assert_eq!(meta.kind, "stay");
            assert_eq!(meta.ids, ["stay-arrival"]);
            assert_eq!(meta.selected_id, None);
            assert!(meta.room_summary.is_none());
            assert!(!meta.has_next);
            let kinds: std::collections::BTreeSet<&str> =
                snap.records.iter().map(|r| r.kind.as_str()).collect();
            for kind in [
                "stay",
                "guest",
                "reservation",
                "guest_account",
                "room",
                "room_type",
                "rate",
            ] {
                assert!(kinds.contains(kind), "missing {kind}");
            }
            assert!(!snap.records.iter().any(|r| r.id == "stay-south"));
            assert!(!snap.records.iter().any(|r| r.id == "foreign-stay"));
            assert!(!snap.records.iter().any(|r| r.id == "foreign-room"));
            assert_eq!(first.properties.len(), 1);
            assert_eq!(first.properties[0].id, "property-1");
            let lead = snap
                .records
                .iter()
                .find(|r| r.id == "stay-arrival")
                .unwrap();
            assert_eq!(lead.data["guestId"], "guest-1");
            assert_eq!(lead.data["roomId"], "room-1");
            assert_eq!(lead.data["state"], "reserved");
            let guest = snap.records.iter().find(|r| r.id == "guest-1").unwrap();
            assert_eq!(guest.data["name"], "Arrival Guest");
            let reread = desk(&pool, desk_actor(), ok_pkgs(), desk_sel("arrivals"))
                .await
                .unwrap();
            assert_eq!(
                serde_json::to_value(&reread).unwrap(),
                serde_json::to_value(&first).unwrap()
            );
            assert_eq!(
                ids(
                    &desk(&pool, desk_actor(), ok_pkgs(), desk_sel("departures"))
                        .await
                        .unwrap()
                ),
                ["stay-overdue", "stay-inhouse"]
            );
            assert_eq!(
                ids(&desk(&pool, desk_actor(), ok_pkgs(), desk_sel(""))
                    .await
                    .unwrap()),
                ["stay-overdue", "stay-inhouse", "stay-arrival"]
            );
            let mut picked = desk_sel("arrivals");
            picked.selected_id = Some("stay-inhouse".into());
            let picked = desk(&pool, desk_actor(), ok_pkgs(), picked).await.unwrap();
            assert_eq!(selected(&picked).as_deref(), Some("stay-inhouse"));
            assert!(
                picked
                    .snapshot
                    .as_ref()
                    .unwrap()
                    .records
                    .iter()
                    .any(|r| r.id == "stay-inhouse")
            );
            let mut missing = desk_sel("arrivals");
            missing.selected_id = Some("stay-missing".into());
            let missing = desk(&pool, desk_actor(), ok_pkgs(), missing).await.unwrap();
            assert_eq!(selected(&missing), None);
            assert_eq!(ids(&missing), ["stay-arrival"]);
            let mut foreign_pick = desk_sel("arrivals");
            foreign_pick.selected_id = Some("foreign-stay".into());
            let foreign_pick = desk(&pool, desk_actor(), ok_pkgs(), foreign_pick)
                .await
                .unwrap();
            assert_eq!(selected(&foreign_pick), None);
            assert_eq!(ids(&foreign_pick), ["stay-arrival"]);
            assert!(
                !foreign_pick
                    .snapshot
                    .as_ref()
                    .unwrap()
                    .records
                    .iter()
                    .any(|r| r.id == "foreign-stay")
            );
            denied(
                desk(
                    &pool,
                    actor("company", Some("north"), &[]),
                    ok_pkgs(),
                    desk_sel("arrivals"),
                )
                .await,
                "PERMISSION_REQUIRED",
                FailureKind::Forbidden,
            );
            denied(
                desk(
                    &pool,
                    actor("company", Some("north"), &["pms.read", "pms.reservations"]),
                    ok_pkgs(),
                    desk_sel("arrivals"),
                )
                .await,
                "PMS_FRONTDESK_REQUIRED",
                FailureKind::Forbidden,
            );
            let mut no_mod = desk_actor();
            no_mod.modules = vec!["finance".into()];
            denied(
                desk(&pool, no_mod, ok_pkgs(), desk_sel("arrivals")).await,
                "MODULE_FORBIDDEN",
                FailureKind::Forbidden,
            );
            let mut dept = desk_actor();
            dept.department_id = Some("dept".into());
            denied(
                desk(&pool, dept, ok_pkgs(), desk_sel("arrivals")).await,
                "PMS_BRANCH_REQUIRED",
                FailureKind::Forbidden,
            );
            denied(
                desk(
                    &pool,
                    expired(desk_actor()),
                    ok_pkgs(),
                    desk_sel("arrivals"),
                )
                .await,
                "WORK_CONTEXT_CHANGED",
                FailureKind::Conflict,
            );
            denied(
                desk(
                    &pool,
                    desk_actor(),
                    Pkgs {
                        enforced: true,
                        allowed: false,
                    },
                    desk_sel("arrivals"),
                )
                .await,
                "PACKAGE_REQUIRED",
                FailureKind::Forbidden,
            );
            denied(
                desk(&pool, desk_actor(), ok_pkgs(), desk_sel("bogus")).await,
                "PMS_FRONT_DESK_REQUEST_INVALID",
                FailureKind::InvalidInput,
            );
            let mut missing_property = desk_sel("arrivals");
            missing_property.property_id = Some("missing".into());
            denied(
                desk(&pool, desk_actor(), ok_pkgs(), missing_property).await,
                "PMS_NOT_FOUND",
                FailureKind::NotFound,
            );
            let south = actor("company", Some("south"), &["pms.read", "pms.frontdesk"]);
            denied(
                desk(&pool, south.clone(), ok_pkgs(), desk_sel("arrivals")).await,
                "PMS_NOT_FOUND",
                FailureKind::NotFound,
            );
            let mut south_sel = desk_sel("arrivals");
            south_sel.property_id = Some("property-2".into());
            assert_eq!(
                ids(&desk(&pool, south, ok_pkgs(), south_sel).await.unwrap()),
                ["stay-south"]
            );
            denied(
                desk(
                    &pool,
                    actor("other", Some("other"), &["pms.read", "pms.frontdesk"]),
                    ok_pkgs(),
                    desk_sel("arrivals"),
                )
                .await,
                "PMS_NOT_FOUND",
                FailureKind::NotFound,
            );
            let mut ghost_sel = desk_sel("arrivals");
            ghost_sel.property_id = None;
            let ghost = desk(
                &pool,
                actor("ghost", Some("ghost"), &["pms.read", "pms.frontdesk"]),
                ok_pkgs(),
                ghost_sel,
            )
            .await
            .unwrap();
            assert!(ghost.snapshot.is_none());
            assert!(ghost.properties.is_empty());
            sqlx::query("UPDATE pms_records SET data_json=replace(data_json,'Arrival Guest','Arrival Guest Renamed'),updated_at=2 WHERE id='guest-1'")
                .execute(pool.raw())
                .await
                .unwrap();
            let renamed = desk(&pool, desk_actor(), ok_pkgs(), desk_sel("arrivals"))
                .await
                .unwrap();
            assert_eq!(ids(&renamed), ["stay-arrival"]);
            let guest = renamed
                .snapshot
                .as_ref()
                .unwrap()
                .records
                .iter()
                .find(|r| r.id == "guest-1")
                .unwrap();
            assert_eq!(guest.data["name"], "Arrival Guest Renamed");
        })
    });
}
