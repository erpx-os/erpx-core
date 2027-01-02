//! PMS-owned source union and payout-source reads over migrated PostgreSQL.
//!
//! Proves the exact `pmsSourcesSql` union for records, transfer requests and
//! charge corrections, plus the refund payout `originalId` lookup.
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_pms_server::public::pms_social_event::{
    PMS_SOURCES_SQL, pms_social_payout_source, pms_social_source, pms_social_source_for_company,
};

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,\
         version,created_by,updated_at) VALUES\
         ('property','company','branch','Grand Hotel','2026-10-05','open','{}',1,'creator',100),\
         ('other-property','other','branch','Other Hotel','2026-10-05','open','{}',1,'creator',100);\
         INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES\
         ('reservation','property','reservation','{\"state\":\"confirmed\",\"guestAccountId\":\"guest\"}',4,100),\
         ('folio','property','guest_account','{}',1,100),\
         ('shift','property','shift','{\"userId\":\"cashier\"}',1,100),\
         ('entry','property','entry','{\"originalId\":\"refund\"}',1,100),\
         ('refund','property','refund','{\"state\":\"pending\",\"requestedBy\":\"cashier\"}',2,100),\
         ('empty-entry','property','entry','{}',1,100);\
         INSERT INTO pms_transfer_requests(id,company_id,property_id,guest_account_id,shift_id,kind,\
         business_date,currency,amount_minor,reference,state,version,recorded_by,created_at,updated_at) VALUES\
         ('transfer','company','property','folio','shift','receipt','2026-10-05','THB',1000,'ref-1',\
          'pending',5,'cashier',100,100);\
         INSERT INTO pms_charge_corrections(id,company_id,property_id,entry_id,guest_account_id,status,\
         version,reason,requested_by,created_at,updated_at) VALUES\
         ('correction','company','property','entry','folio','pending',3,'Wrong charge','cashier',100,100);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn source_union_reads_records_transfers_and_corrections() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();

        let reservation =
            pms_social_source(&mut connection, Some("reservation"), "company", "property")
                .await
                .unwrap()
                .unwrap();
        assert_eq!(reservation.id, "reservation");
        assert_eq!(reservation.kind, "reservation");
        assert_eq!(reservation.company_id, "company");
        assert_eq!(reservation.branch_id, "branch");
        assert_eq!(reservation.property_name, "Grand Hotel");
        assert_eq!(reservation.property_id, "property");
        assert_eq!(reservation.business_date, "2026-10-05");
        assert_eq!(reservation.version, 4);
        assert_eq!(reservation.data_json["state"], "confirmed");
        assert_eq!(reservation.data_json["guestAccountId"], "guest");
        assert_eq!(reservation.capability(), Some("pms.reservations"));
        let reservation_link = reservation.link().unwrap();
        assert_eq!(reservation_link.href, "/pms/reservations?property=property&record=reservation&guestAccount=guest");
        assert_eq!(reservation_link.title, "Grand Hotel · Reservation");

        let transfer = pms_social_source(&mut connection, Some("transfer"), "company", "property")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(transfer.kind, "transfer");
        assert_eq!(transfer.version, 5);
        assert_eq!(transfer.data_json["state"], "pending");
        assert_eq!(transfer.data_json["recordedBy"], "cashier");
        assert_eq!(transfer.data_json["guestAccountId"], "folio");
        assert_eq!(transfer.capability(), Some("pms.guest-accounts"));
        assert_eq!(transfer.link().unwrap().href, "/pms/guest-accounts?property=property&record=transfer&guestAccount=folio&queue=approval");

        let correction =
            pms_social_source(&mut connection, Some("correction"), "company", "property")
                .await
                .unwrap()
                .unwrap();
        assert_eq!(correction.kind, "correction");
        assert_eq!(correction.version, 3);
        assert_eq!(correction.data_json["state"], "pending");
        assert_eq!(correction.data_json["requestedBy"], "cashier");
        assert_eq!(correction.link().unwrap().href, "/pms/guest-accounts?property=property&record=correction&guestAccount=folio&queue=corrections");
        assert_eq!(
            pms_social_source_for_company(&mut connection, "correction", "company")
                .await
                .unwrap(),
            Some(correction)
        );
        assert!(
            pms_social_source_for_company(&mut connection, "correction", "other")
                .await
                .unwrap()
                .is_none()
        );

        // Company/property filters and a null source id fail closed.
        assert!(
            pms_social_source(&mut connection, Some("reservation"), "other", "property")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            pms_social_source(
                &mut connection,
                Some("reservation"),
                "company",
                "other-property"
            )
            .await
            .unwrap()
            .is_none()
        );
        assert!(
            pms_social_source(&mut connection, None, "company", "property")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            pms_social_source(&mut connection, Some("transfer"), "other", "property")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            pms_social_source(&mut connection, Some("correction"), "other", "property")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            pms_social_source_for_company(&mut connection, "transfer", "other")
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            pms_social_source(&mut connection, Some("transfer"), "company", "property")
                .await
                .unwrap(),
            Some(transfer)
        );
    })
    .await;
}

#[tokio::test]
async fn payout_source_reads_the_refund_original_id() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        assert_eq!(
            pms_social_payout_source(&mut connection, "entry", "property")
                .await
                .unwrap(),
            Some("refund".into())
        );
        assert_eq!(
            pms_social_payout_source(&mut connection, "empty-entry", "property")
                .await
                .unwrap(),
            None
        );
        assert_eq!(
            pms_social_payout_source(&mut connection, "entry", "other-property")
                .await
                .unwrap(),
            None
        );
        assert_eq!(
            pms_social_payout_source(&mut connection, "reservation", "property")
                .await
                .unwrap(),
            None,
            "only kind='entry' is a payout source"
        );
    })
    .await;
}

#[test]
fn retained_union_keeps_three_branches() {
    assert_eq!(PMS_SOURCES_SQL.matches("UNION ALL").count(), 2);
    assert!(PMS_SOURCES_SQL.contains("FROM pms_records r JOIN pms_properties p"));
    assert!(PMS_SOURCES_SQL.contains("FROM pms_transfer_requests t"));
    assert!(PMS_SOURCES_SQL.contains("FROM pms_charge_corrections c"));
}

#[tokio::test]
async fn record_source_snapshot_carries_inner_kind_property_and_guest() {
    use erpx_pms_server::public::record_source::read_record_source;
    use erpx_platform_shared_server::public::CompanyId;
    use sqlx::Connection;
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let company = CompanyId::new("company").unwrap();

        // Reservation: inner kind, property identity and guest link ride
        // alongside the unchanged portable pms_record snapshot.
        let reservation = read_record_source(&mut tx, &company, "reservation")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(reservation.data().kind.as_str(), "pms_record");
        assert_eq!(reservation.data().title, "Grand Hotel · Reservation");
        assert_eq!(reservation.inner_kind(), "reservation");
        assert_eq!(reservation.property_id(), "property");
        assert_eq!(reservation.property_name(), "Grand Hotel");
        assert_eq!(reservation.guest_account_id(), Some("guest"));
        assert_eq!(reservation.link().kind, "reservation");
        assert_eq!(reservation.link().property_id, "property");
        assert_eq!(reservation.link().guest_account_id.as_deref(), Some("guest"));
        reservation.require_current(&mut tx).await.unwrap();

        // Guest-account record: kind exposes the self-guest mapping the
        // TS link derives (guestAccount = record id) without inventing one.
        let folio = read_record_source(&mut tx, &company, "folio")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(folio.inner_kind(), "guest_account");
        assert_eq!(folio.property_id(), "property");
        assert_eq!(folio.guest_account_id(), None);

        // Transfer/correction branches carry their guest account columns.
        let transfer = read_record_source(&mut tx, &company, "transfer")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(transfer.inner_kind(), "transfer");
        assert_eq!(transfer.guest_account_id(), Some("folio"));
        let correction = read_record_source(&mut tx, &company, "correction")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(correction.inner_kind(), "correction");
        assert_eq!(correction.property_id(), "property");
        assert_eq!(correction.guest_account_id(), Some("folio"));

        // Absent and foreign-company records stay hidden (None), unchanged.
        assert!(
            read_record_source(&mut tx, &company, "absent-record")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            read_record_source(
                &mut tx,
                &CompanyId::new("other").unwrap(),
                "reservation",
            )
            .await
            .unwrap()
            .is_none()
        );
        tx.rollback().await.unwrap();
    })
    .await;
}
