//! Owner-local tests for the production PostgreSQL collaboration units that do
//! not require a database: scope facts, stable keys, cursors and port shapes.
//! The `inbox_parity_*` section additionally proves `PgInboxUnit` against a
//! leased test PostgreSQL (signed-PG parity with the retained TypeScript
//! inbox reader); those cases skip when `ERPX_TEST_ADMIN_URL` is unset and
//! run in full under the existing test environment.
#[path = "../../support/rust-postgres.rs"]
mod pg_fixture;
use erpx_collaboration_server::public::inbox::{
    InboxCursor, InboxNotificationQuery, InboxScope, InboxTarget, InboxTargetFuture,
    InboxTargetPort, PgInboxUnit, unavailable_targets,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::json;
use erpx_collaboration_server::public::messaging_native::{
    MessagingScope, PgMessagingUnit, direct_key_input,
};
use erpx_collaboration_server::public::messaging_teams::PgMessagingTeamUnit;
use erpx_collaboration_server::public::social::{
    PgSocialUnit, SocialRecordPort, SocialScope, SocialUnit, UnavailableSocialRecords,
};

fn assert_social_unit<T: SocialUnit>() {}
fn assert_social_records<T: SocialRecordPort + ?Sized>() {}
fn assert_inbox_targets<T: InboxTargetPort + ?Sized>() {}

#[test]
fn production_units_implement_the_owner_ports() {
    assert_social_unit::<PgSocialUnit<'static>>();
    assert_social_records::<UnavailableSocialRecords>();
    assert_social_records::<dyn SocialRecordPort>();
    assert_inbox_targets::<dyn InboxTargetPort>();
    let _ = std::mem::size_of::<PgMessagingUnit<'static>>();
    let _ = std::mem::size_of::<PgMessagingTeamUnit<'static>>();
    let _ = std::mem::size_of::<PgInboxUnit<'static>>();
}

#[test]
fn social_scope_maps_the_current_branch_and_role_flags() {
    let scope = SocialScope::new("company", "user", "assignment", "  ", 1_700_000_000_000)
        .unwrap()
        .branch(Some("branch"))
        .unwrap()
        .department(Some("department"))
        .unwrap()
        .assignment_version(4)
        .share_company(true)
        .moderate(true);
    let actor = scope.actor();
    assert_eq!(actor.display_name, "user");
    assert_eq!(actor.branch_id.as_deref(), Some("branch"));
    assert_eq!(actor.department_id.as_deref(), Some("department"));
    assert!(actor.can_share_company);
    assert!(actor.can_moderate);
    assert_eq!(scope.assignment_version, 4);
    assert!(SocialScope::new("company", "", "assignment", "User", 1).is_err());
    assert!(SocialScope::new("", "user", "assignment", "User", 1).is_err());
}

#[test]
fn messaging_scope_and_direct_key_are_stable() {
    let scope = MessagingScope::new("company", "user", "assignment", "User", 1)
        .unwrap()
        .assignment_version(3);
    assert_eq!(scope.actor().user_id, "user");
    assert_eq!(scope.assignment_version, 3);
    assert_eq!(
        direct_key_input("company", &["a".into(), "b".into()]),
        "company:[\"a\",\"b\"]"
    );
    assert!(MessagingScope::new("company", "", "assignment", "User", 1).is_err());
}

#[test]
fn inbox_cursor_is_opaque_bounded_and_round_trips() {
    let cursor = InboxCursor {
        at: 1_700_000_000_000,
        id: "delivery-1".into(),
    };
    let encoded = cursor.encode();
    assert!(!encoded.contains(':'));
    assert_eq!(InboxCursor::decode(&encoded).unwrap(), cursor);
    for invalid in ["", "not base64!", "e30", "W10", "eyJhdCI6MX0"] {
        assert_eq!(
            InboxCursor::decode(invalid).unwrap_err().code,
            "INVALID_CURSOR"
        );
    }
    assert!(InboxScope::new("company", "user", "assignment", 1).is_ok());
    assert!(InboxScope::new("company", "", "assignment", 1).is_err());
}

// ---------------------------------------------------------------------------
// Signed-PG parity: PgInboxUnit vs the retired TypeScript inbox reader.
// Every case pins the exact native envelopes/codes that mirror the former
// TS reader: page items
// (camelCase keys, href/source shapes), cursor bytes (base64url of
// `{"at":..,"id":..}`, byte-identical to the TS Buffer encoding), and
// BusinessError (kind, code, message) triples. Retained intentional
// divergences are pinned as-is: unknown category is an error here (the TS
// application layer silently cleared it; the native HTTP ingress rejects
// it with the same code), limit clamps at the unit (HTTP ingress rejects
// out-of-range instead), membership/transaction guards are native-only,
// and `source` serializes as null where TS left it undefined.
struct ParityProbe;

impl InboxTargetPort for ParityProbe {
    fn target<'a>(
        &'a mut self,
        _connection: &'a mut sqlx::PgConnection,
        _company_id: &'a str,
        _user_id: &'a str,
        source_type: &'a str,
        source_id: &'a str,
        source_version: i64,
    ) -> InboxTargetFuture<'a> {
        Box::pin(async move {
            if let Some(id) = source_id.strip_prefix("ok-") {
                let _ = id;
                return Ok(Some(InboxTarget {
                    href: Some(format!("/ok/{source_id}")),
                    source: Some(json!({
                        "kind": source_type,
                        "id": source_id,
                        "version": source_version,
                    })),
                }));
            }
            if source_id.starts_with("denied-") {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PERMISSION_REQUIRED",
                    "Your selected role does not grant this permission.",
                ));
            }
            if source_id.starts_with("gone-") {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "GONE_NOT_FOUND",
                    "Gone.",
                ));
            }
            if source_id.starts_with("unsupported-") {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "INBOX_TARGET_SOURCE_UNSUPPORTED",
                    "This Inbox source is not part of the retained projection.",
                ));
            }
            if source_id.starts_with("broken-") {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "PROBE_UNAVAILABLE",
                    "Probe boiling.",
                ));
            }
            Ok(None)
        })
    }
}

fn pg_available(case: &str) -> bool {
    match std::env::var("ERPX_TEST_ADMIN_URL") {
        Ok(value) if !value.is_empty() => true,
        _ => {
            eprintln!(
                "SKIP {case}: ERPX_TEST_ADMIN_URL unset; signed-PG parity runs under the existing test env"
            );
            false
        }
    }
}

fn assert_business(
    error: PgTransactionError<BusinessError>,
    kind: FailureKind,
    code: &str,
    message: &str,
) {
    match error {
        PgTransactionError::Business(error) => {
            assert_eq!(error.kind, kind, "kind for {code}");
            assert_eq!(error.code, code);
            assert_eq!(error.message, message);
        }
        other => panic!("expected business error {code}, got {other:?}"),
    }
}

async fn parity_migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn parity_seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES \
         ('co','company','co','Co',NULL,'co',NULL,'active'); \
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','reader','Reader',false,1,'active') ON CONFLICT DO NOTHING; \
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','reader',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0) ON CONFLICT DO NOTHING; \
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES \
         ('grant-1','user-1','reader','[]','co',0,9007199254740991,1,'holding'), \
         ('grant-2','user-2','reader','[]','co',0,9007199254740991,1,'holding'), \
         ('grant-3','user-3','reader','[]','co',0,9007199254740991,1,'holding'), \
         ('grant-4','user-4','reader','[]','co',0,9007199254740991,1,'holding'); \
         INSERT INTO hr_people(id,user_id,company_id,legal_name,preferred_name,email,country_code,status,created_by,created_at,updated_at,merged_into_id) VALUES \
         ('person-1','user-1','co','User One','User One','one@example.test','TH','active','fixture',0,0,NULL), \
         ('person-2','user-2','co','User Two','User Two','two@example.test','TH','active','fixture',0,0,NULL), \
         ('person-3','user-3','co','User Three','User Three','three@example.test','TH','inactive','fixture',0,0,NULL), \
         ('person-4','user-4','co','User Four','User Four','four@example.test','TH','active','fixture',0,0,'person-1'); \
         INSERT INTO calendar_appointments(id,company_id,organizer_person_id,title,starts_at,ends_at,timezone,status,version,created_by,created_at,updated_at) VALUES \
         ('appt-invited','co','person-1','Invited',10,20,'Asia/Bangkok','scheduled',7,'user-2',0,0), \
         ('appt-uninvited','co','person-1','Secret',10,20,'Asia/Bangkok','scheduled',1,'user-2',0,0), \
         ('appt-removed','co','person-1','Removed',10,20,'Asia/Bangkok','scheduled',2,'user-2',0,0); \
         INSERT INTO calendar_attendees(company_id,appointment_id,user_id,person_id,attendance,response,reminder_minutes) VALUES \
         ('co','appt-invited','user-1','person-1','required','accepted',15); \
         INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at) VALUES \
         ('notice-ok','co','user-2','Notice ok','Body ok','{\"kind\":\"named\",\"ids\":[]}',3,50), \
         ('notice-second','co','user-2','Notice second','Body second','{\"kind\":\"named\",\"ids\":[]}',2,60); \
         INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at) VALUES \
         ('evt-page-a','co','key-page-a','task','ok-page-a',1,'work','Page A',200), \
         ('evt-page-b','co','key-page-b','task','ok-page-b',1,'work','Page B',200), \
         ('evt-page-c','co','key-page-c','task','ok-page-c',1,'work','Page C',200), \
         ('evt-notice-ok','co','notice:notice-ok','notice','notice-ok',1,'notice','Notice ok',100), \
         ('evt-notice-missing','co','key-notice-missing','notice','notice-missing',1,'notice','Notice gone',100), \
         ('evt-cal-inv','co','key-cal-inv','calendar_appointment','appt-invited',7,'calendar','Appointment ready',99), \
         ('evt-cal-uninv','co','key-cal-uninv','calendar_appointment','appt-uninvited',1,'calendar','Secret appointment',99), \
         ('evt-cal-missing','co','key-cal-missing','calendar_appointment','appt-missing',1,'calendar','Missing appointment',98), \
         ('evt-cal-rem','co','key-cal-rem','calendar_removed','appt-removed',2,'calendar','Meeting changed',98), \
         ('evt-cal-rem-missing','co','key-cal-rem-missing','calendar_removed','appt-missing',1,'calendar','Removed missing',97), \
         ('evt-task-ok','co','key-task-ok','task','ok-1',1,'work','Task ok',96), \
         ('evt-task-denied','co','key-task-denied','task','denied-1',1,'work','Task denied',95), \
         ('evt-leave-gone','co','key-leave-gone','leave','gone-1',1,'work','Leave gone',94), \
         ('evt-task-unsup','co','key-task-unsup','task','unsupported-1',1,'work','Task unsupported',93), \
         ('evt-unknown','co','key-unknown','future_source','ok-1',1,'work','Future source',92), \
         ('evt-task-read','co','key-task-read','task','ok-read',1,'work','Task read',91), \
         ('evt-task-arch','co','key-task-arch','task','ok-arch',1,'work','Task archived',90), \
         ('evt-weird','co','key-weird','task','ok-weird',1,'system','Weird category',89); \
         INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at,read_at,archived_at) VALUES \
         ('del-page-a','evt-page-a','co','user-1',200,NULL,NULL), \
         ('del-page-b','evt-page-b','co','user-1',200,NULL,NULL), \
         ('del-page-c','evt-page-c','co','user-1',200,NULL,NULL), \
         ('del-notice-ok','evt-notice-ok','co','user-1',100,NULL,NULL), \
         ('del-notice-missing','evt-notice-missing','co','user-1',100,NULL,NULL), \
         ('del-cal-inv','evt-cal-inv','co','user-1',99,NULL,NULL), \
         ('del-cal-uninv','evt-cal-uninv','co','user-1',99,NULL,NULL), \
         ('del-cal-missing','evt-cal-missing','co','user-1',98,NULL,NULL), \
         ('del-cal-rem','evt-cal-rem','co','user-1',98,NULL,NULL), \
         ('del-cal-rem-missing','evt-cal-rem-missing','co','user-1',97,NULL,NULL), \
         ('del-task-ok','evt-task-ok','co','user-1',96,NULL,NULL), \
         ('del-task-denied','evt-task-denied','co','user-1',95,NULL,NULL), \
         ('del-leave-gone','evt-leave-gone','co','user-1',94,NULL,NULL), \
         ('del-task-unsup','evt-task-unsup','co','user-1',93,NULL,NULL), \
         ('del-unknown','evt-unknown','co','user-1',92,NULL,NULL), \
         ('del-task-read','evt-task-read','co','user-1',91,5,NULL), \
         ('del-task-arch','evt-task-arch','co','user-1',90,NULL,5), \
         ('del-weird','evt-weird','co','user-1',89,NULL,NULL)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn parity_scope(assignment: &str, version: i64) -> InboxScope {
    InboxScope::new("co", "user-1", assignment, 1)
        .unwrap()
        .assignment_version(version)
}

async fn parity_page(
    pool: DatabasePool,
    assignment: &str,
    version: i64,
    query: InboxNotificationQuery,
    personal: bool,
) -> Result<
    erpx_collaboration_server::public::inbox::InboxPageData,
    PgTransactionError<BusinessError>,
> {
    let assignment = assignment.to_owned();
    PgUnitOfWork::new(pool)
        .run_once(TransactionOptions::default(), move |connection| {
            Box::pin(async move {
                let scope = parity_scope(&assignment, version);
                let mut probe = ParityProbe;
                let mut unit = PgInboxUnit::new(connection, scope, &mut probe);
                if personal {
                    unit = unit.for_personal_deliveries();
                }
                unit.notifications(query).await
            })
        })
        .await
}

fn parity_query(
    view: Option<&str>,
    category: Option<&str>,
    search: &str,
    cursor: Option<String>,
    limit: usize,
) -> InboxNotificationQuery {
    InboxNotificationQuery {
        view: view.map(str::to_owned),
        category: category.map(str::to_owned),
        search: search.to_owned(),
        cursor,
        limit,
    }
}

#[tokio::test]
async fn inbox_parity_page_projection_matches_ts_reader_rows() {
    if !pg_available("inbox_parity_page_projection_matches_ts_reader_rows") {
        return;
    }
    pg_fixture::with_database(2, |pool| async move {
        parity_migrate(&pool).await;
        parity_seed(&pool).await;
        let page = parity_page(
            pool.clone(),
            "grant-1",
            1,
            parity_query(Some("all"), None, "", None, 100),
            false,
        )
        .await
        .unwrap();
        let shown: Vec<(&str, &str)> = page
            .items
            .iter()
            .map(|item| (item.id.as_str(), item.source_id.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("del-page-c", "ok-page-c"),
                ("del-page-b", "ok-page-b"),
                ("del-page-a", "ok-page-a"),
                ("del-notice-ok", "notice-ok"),
                ("del-cal-inv", "appt-invited"),
                ("del-cal-rem", "appt-removed"),
                ("del-task-ok", "ok-1"),
                ("del-task-read", "ok-read"),
                ("del-weird", "ok-weird"),
            ],
            "dropped: notice missing, calendar uninvited/missing, staff denied/gone/unsupported, unknown type; archived always excluded"
        );
        assert!(!page.has_more);
        assert_eq!(page.next_cursor, None);
        let calendar = page
            .items
            .iter()
            .find(|item| item.id == "del-cal-inv")
            .unwrap();
        assert_eq!(
            serde_json::to_value(calendar).unwrap(),
            json!({
                "id": "del-cal-inv",
                "eventId": "evt-cal-inv",
                "category": "calendar",
                "message": "Appointment ready",
                "href": "/calendar?event=appointment:appt-invited",
                "createdAt": 99,
                "readAt": null,
                "archivedAt": null,
                "sourceType": "calendar_appointment",
                "sourceId": "appt-invited",
                "source": {
                    "kind": "calendar_appointment",
                    "id": "appt-invited",
                    "version": 7,
                    "href": "/calendar?event=appointment:appt-invited",
                    "label": "Appointment",
                },
            }),
            "exact TS SourceRecordReference envelope for an invited appointment"
        );
        let notice = page
            .items
            .iter()
            .find(|item| item.id == "del-notice-ok")
            .unwrap();
        assert_eq!(notice.href, None);
        assert_eq!(notice.source, None);
        let task = page
            .items
            .iter()
            .find(|item| item.id == "del-task-ok")
            .unwrap();
        assert_eq!(task.href.as_deref(), Some("/ok/ok-1"));
        assert_eq!(
            task.source,
            Some(json!({"kind": "task", "id": "ok-1", "version": 1}))
        );
        let read = page
            .items
            .iter()
            .find(|item| item.id == "del-task-read")
            .unwrap();
        assert_eq!(read.read_at, Some(5));
    })
    .await;
}

#[tokio::test]
async fn inbox_parity_unread_category_search_and_limit_clamp() {
    if !pg_available("inbox_parity_unread_category_search_and_limit_clamp") {
        return;
    }
    pg_fixture::with_database(2, |pool| async move {
        parity_migrate(&pool).await;
        parity_seed(&pool).await;
        let unread = parity_page(
            pool.clone(),
            "grant-1",
            1,
            parity_query(None, None, "", None, 100),
            false,
        )
        .await
        .unwrap();
        assert!(
            unread.items.iter().all(|item| item.id != "del-task-read"),
            "unread view excludes read deliveries like the TS candidates read"
        );
        assert_eq!(unread.items.len(), 8);
        let calendar = parity_page(
            pool.clone(),
            "grant-1",
            1,
            parity_query(Some("all"), Some("calendar"), "", None, 100),
            false,
        )
        .await
        .unwrap();
        let ids: Vec<&str> = calendar.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["del-cal-inv", "del-cal-rem"]);
        let searched = parity_page(
            pool.clone(),
            "grant-1",
            1,
            parity_query(Some("all"), None, "meeting", None, 100),
            false,
        )
        .await
        .unwrap();
        let ids: Vec<&str> = searched.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["del-cal-rem"], "preview ILIKE search, TS-identical");
        let clamped = parity_page(
            pool.clone(),
            "grant-1",
            1,
            parity_query(Some("all"), None, "", None, 0),
            false,
        )
        .await
        .unwrap();
        assert_eq!(clamped.items.len(), 1, "unit limit clamps to 1 like TS");
        assert!(clamped.has_more);
    })
    .await;
}

#[tokio::test]
async fn inbox_parity_cursor_bytes_and_paging_match_ts() {
    if !pg_available("inbox_parity_cursor_bytes_and_paging_match_ts") {
        return;
    }
    // Byte-identical to TS Buffer.from(JSON.stringify({at,id})).toString("base64url").
    assert_eq!(
        InboxCursor {
            at: 200,
            id: "del-page-b".into()
        }
        .encode(),
        "eyJhdCI6MjAwLCJpZCI6ImRlbC1wYWdlLWIifQ"
    );
    pg_fixture::with_database(2, |pool| async move {
        parity_migrate(&pool).await;
        parity_seed(&pool).await;
        let first = parity_page(
            pool.clone(),
            "grant-1",
            1,
            parity_query(Some("all"), None, "Page", None, 2),
            false,
        )
        .await
        .unwrap();
        let ids: Vec<&str> = first.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["del-page-c", "del-page-b"]);
        assert!(first.has_more);
        assert_eq!(
            first.next_cursor.as_deref(),
            Some("eyJhdCI6MjAwLCJpZCI6ImRlbC1wYWdlLWIifQ"),
            "cursor names the last returned item at the same timestamp"
        );
        let second = parity_page(
            pool.clone(),
            "grant-1",
            1,
            parity_query(Some("all"), None, "Page", first.next_cursor.clone(), 2),
            false,
        )
        .await
        .unwrap();
        let ids: Vec<&str> = second.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["del-page-a"], "exact continuation, no overlap or gap");
        assert!(!second.has_more);
        assert_eq!(second.next_cursor, None);
    })
    .await;
}

#[tokio::test]
async fn inbox_parity_invalid_cursor_and_category_keep_ts_codes() {
    if !pg_available("inbox_parity_invalid_cursor_and_category_keep_ts_codes") {
        return;
    }
    pg_fixture::with_database(2, |pool| async move {
        parity_migrate(&pool).await;
        parity_seed(&pool).await;
        let error = parity_page(
            pool.clone(),
            "grant-1",
            1,
            parity_query(None, None, "", Some("not-a-cursor".into()), 10),
            false,
        )
        .await
        .unwrap_err();
        assert_business(
            error,
            FailureKind::InvalidInput,
            "INVALID_CURSOR",
            "Restart the Inbox list.",
        );
        let error = parity_page(
            pool.clone(),
            "grant-1",
            1,
            parity_query(None, Some("bogus"), "", None, 10),
            false,
        )
        .await
        .unwrap_err();
        assert_business(
            error,
            FailureKind::InvalidInput,
            "INBOX_CATEGORY_INVALID",
            "Choose a valid Inbox category.",
        );
    })
    .await;
}

#[tokio::test]
async fn inbox_parity_summary_counts_visible_unread_only() {
    if !pg_available("inbox_parity_summary_counts_visible_unread_only") {
        return;
    }
    pg_fixture::with_database(2, |pool| async move {
        parity_migrate(&pool).await;
        parity_seed(&pool).await;
        let summary = PgUnitOfWork::new(pool.clone())
            .run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    let scope = parity_scope("grant-1", 1);
                    let mut probe = ParityProbe;
                    PgInboxUnit::new(connection, scope, &mut probe)
                        .summary()
                        .await
                })
            })
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(&summary).unwrap(),
            json!({
                "unread": 8,
                "categories": {"work": 4, "calendar": 2, "mention": 0, "notice": 1, "system": 1},
            }),
            "denied/unknown/missing/read/archived rows never inflate the badge; system row counts to system (the unknown-category fold is unreachable: inbox_events_category_check admits only the five TS categories)"
        );
    })
    .await;
}

#[tokio::test]
async fn inbox_parity_field_and_broken_rows_fail_the_read() {
    if !pg_available("inbox_parity_field_and_broken_rows_fail_the_read") {
        return;
    }
    pg_fixture::with_database(2, |pool| async move {
        parity_migrate(&pool).await;
        parity_seed(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at) VALUES \
             ('evt-field','co','key-field','field_service_order','field-1',1,'work','Legacy field',300); \
             INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES \
             ('del-field','evt-field','co','user-1',300)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let error = parity_page(
            pool.clone(),
            "grant-1",
            1,
            parity_query(Some("all"), None, "", None, 100),
            false,
        )
        .await
        .unwrap_err();
        assert_business(
            error,
            FailureKind::Unavailable,
            "NATIVE_FIELD_INBOX_REQUIRED",
            "This Field Inbox operation requires its native owner.",
        );
        sqlx::raw_sql("DELETE FROM inbox_deliveries WHERE id='del-field'")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at) VALUES \
             ('evt-broken','co','key-broken','task','broken-1',1,'work','Broken task',301); \
             INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES \
             ('del-broken','evt-broken','co','user-1',301)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let error = parity_page(
            pool.clone(),
            "grant-1",
            1,
            parity_query(Some("all"), None, "", None, 100),
            false,
        )
        .await
        .unwrap_err();
        assert_business(
            error,
            FailureKind::Unavailable,
            "PROBE_UNAVAILABLE",
            "Probe boiling.",
        );
    })
    .await;
}

#[tokio::test]
async fn inbox_parity_strict_and_personal_port_unavailable() {
    if !pg_available("inbox_parity_strict_and_personal_port_unavailable") {
        return;
    }
    pg_fixture::with_database(2, |pool| async move {
        parity_migrate(&pool).await;
        parity_seed(&pool).await;
        let strict = PgUnitOfWork::new(pool.clone())
            .run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    let scope = parity_scope("grant-1", 1);
                    let mut targets = unavailable_targets();
                    PgInboxUnit::new(connection, scope, &mut targets)
                        .notifications(parity_query(Some("all"), Some("work"), "", None, 100))
                        .await
                })
            })
            .await
            .unwrap_err();
        assert_business(
            strict,
            FailureKind::Unavailable,
            "INBOX_TARGET_PORT_UNAVAILABLE",
            "This Inbox destination requires its owning workspace.",
        );
        let personal = PgUnitOfWork::new(pool.clone())
            .run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    let scope = parity_scope("grant-1", 1);
                    let mut targets = unavailable_targets();
                    PgInboxUnit::new(connection, scope, &mut targets)
                        .for_personal_deliveries()
                        .notifications(parity_query(Some("all"), None, "", None, 100))
                        .await
                })
            })
            .await
            .unwrap();
        assert_eq!(
            personal.items.len(),
            3,
            "personal deliveries keep notice + calendar proofs and drop unbound staff rows"
        );
    })
    .await;
}

#[tokio::test]
async fn inbox_parity_membership_version_and_transaction_guards() {
    if !pg_available("inbox_parity_membership_version_and_transaction_guards") {
        return;
    }
    pg_fixture::with_database(2, |pool| async move {
        parity_migrate(&pool).await;
        parity_seed(&pool).await;
        async fn summary_with(
            pool: DatabasePool,
            assignment: &'static str,
            version: i64,
        ) -> Result<
            erpx_collaboration_server::public::inbox::InboxSummaryData,
            PgTransactionError<BusinessError>,
        > {
            PgUnitOfWork::new(pool)
                .run_once(TransactionOptions::default(), move |connection| {
                    Box::pin(async move {
                        let scope = parity_scope(assignment, version);
                        let mut probe = ParityProbe;
                        PgInboxUnit::new(connection, scope, &mut probe)
                            .summary()
                            .await
                    })
                })
                .await
        }
        let error = summary_with(pool.clone(), "grant-missing", 1)
            .await
            .unwrap_err();
        assert_business(
            error,
            FailureKind::Forbidden,
            "MEMBERSHIP_REQUIRED",
            "Current Company membership is required.",
        );
        let error = summary_with(pool.clone(), "grant-1", 99)
            .await
            .unwrap_err();
        assert_business(
            error,
            FailureKind::Conflict,
            "INBOX_SOURCE_CHANGED",
            "Your selected assignment changed. Refresh and retry.",
        );
        let error = summary_with(pool.clone(), "grant-1", 0)
            .await
            .unwrap_err();
        assert_business(
            error,
            FailureKind::Conflict,
            "INBOX_SOURCE_CHANGED",
            "Your selected assignment changed. Refresh and retry.",
        );
        let mut connection = pool.raw().acquire().await.unwrap();
        let scope = parity_scope("grant-1", 1);
        let mut probe = ParityProbe;
        let error = PgInboxUnit::new(&mut connection, scope, &mut probe)
            .notifications(parity_query(None, None, "", None, 10))
            .await
            .unwrap_err();
        assert_business(
            error,
            FailureKind::Unavailable,
            "INBOX_TRANSACTION_REQUIRED",
            "The Inbox read requires its retained connection transaction.",
        );
    })
    .await;
}

#[tokio::test]
async fn inbox_parity_people_and_notices_envelopes() {
    if !pg_available("inbox_parity_people_and_notices_envelopes") {
        return;
    }
    pg_fixture::with_database(2, |pool| async move {
        parity_migrate(&pool).await;
        parity_seed(&pool).await;
        let people = PgUnitOfWork::new(pool.clone())
            .run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    let scope = parity_scope("grant-1", 1);
                    let mut probe = ParityProbe;
                    let mut unit = PgInboxUnit::new(connection, scope, &mut probe);
                    let all = unit.people("").await?;
                    let filtered = unit.people("two").await?;
                    Ok((all, filtered))
                })
            })
            .await
            .unwrap();
        assert_eq!(
            people.0,
            [
                json!({"id": "user-1", "name": "User One", "email": "one@example.test"}),
                json!({"id": "user-2", "name": "User Two", "email": "two@example.test"}),
            ],
            "active, unmerged Company people only (inactive user-3 and merged user-4 excluded)"
        );
        assert_eq!(
            people.1,
            [json!({"id": "user-2", "name": "User Two", "email": "two@example.test"})]
        );
        let notices = PgUnitOfWork::new(pool.clone())
            .run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    let scope = InboxScope::new("co", "user-2", "grant-2", 1)
                        .unwrap()
                        .assignment_version(1);
                    let mut probe = ParityProbe;
                    let mut unit = PgInboxUnit::new(connection, scope, &mut probe);
                    let sent = unit.notices().await?;
                    let one = unit.notice("notice-ok").await?;
                    let missing = unit.notice("notice-missing").await?;
                    Ok((sent, one, missing))
                })
            })
            .await
            .unwrap();
        assert_eq!(
            notices.0,
            [
                json!({"id": "notice-second", "title": "Notice second", "accepted_count": 2, "created_at": 60, "delivered_count": 0}),
                json!({"id": "notice-ok", "title": "Notice ok", "accepted_count": 3, "created_at": 50, "delivered_count": 1}),
            ]
        );
        assert_eq!(
            notices.1,
            Some(json!({
                "id": "notice-ok",
                "title": "Notice ok",
                "body": "Body ok",
                "recipient_count": 3,
                "created_at": 50,
                "acceptedCount": 3,
                "completedCount": 1,
            })),
            "notice detail keeps both snake_case counts and camelCase aliases"
        );
        assert_eq!(notices.2, None);
        let foreign = PgUnitOfWork::new(pool.clone())
            .run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    let scope = parity_scope("grant-1", 1);
                    let mut probe = ParityProbe;
                    PgInboxUnit::new(connection, scope, &mut probe)
                        .notice("notice-ok")
                        .await
                })
            })
            .await
            .unwrap();
        assert_eq!(foreign, None, "notices are sender-scoped");
    })
    .await;
}
