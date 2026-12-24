#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_files_server::public::generic_descriptor_policy::{
    GenericDescriptorActor, GenericDescriptorFacts,
};
use erpx_files_server::public::rfq_evidence_binding::{
    PgRfqEvidenceBinding, RfqEvidenceBinding,
};
use erpx_files_server::public::rfq_request_attachments::read_rfq_request_attachments;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;

#[tokio::test]
async fn attachment_rows_match_records_source_filter_and_order() {
    fixture::with_database(2, |pool| async move {
        let mut c = pool.raw().acquire().await.unwrap();
        sqlx::raw_sql("CREATE TABLE attachments(id text primary key, owner_type text NOT NULL, owner_id text NOT NULL, original_name text NOT NULL, media_type text NOT NULL, bytes bigint NOT NULL, checksum_sha256 text NOT NULL, purpose text NOT NULL, revision bigint NOT NULL, created_at bigint NOT NULL, revoked_at bigint); INSERT INTO attachments VALUES ('b','employee_request','r','B','image/png',5,'bb','request_evidence',2,1,NULL),('a','employee_request','r','A','image/png',4,'aa','request_evidence',1,1,NULL),('later','employee_request','r','Later','image/png',6,'cc','fulfillment',3,2,NULL),('revoked','employee_request','r','Gone','image/png',7,'dd','request_evidence',1,0,2),('foreign','employee_request','other','Foreign','image/png',1,'ee','request_evidence',1,0,NULL),('type','other','r','Other','image/png',1,'ff','request_evidence',1,0,NULL)").execute(&mut *c).await.unwrap();
        let rows = read_rfq_request_attachments(&mut c, "r").await.unwrap();
        assert_eq!(rows.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["a", "b", "later"]);
        assert_eq!((rows[0].original_name.as_str(), rows[0].bytes, rows[0].revision), ("A", 4, 1));
        assert!(read_rfq_request_attachments(&mut c, "missing").await.unwrap().is_empty());
    }).await;
}

fn rfq_actor() -> GenericDescriptorActor {
    GenericDescriptorActor {
        user_id: "user-1".into(),
        company_id: "company-1".into(),
        branch_id: Some("branch-1".into()),
        department_id: None,
        permissions: vec!["commerce.purchase".into()],
    }
}

fn rfq_facts() -> GenericDescriptorFacts {
    GenericDescriptorFacts {
        company_id: "company-1".into(),
        branch_id: Some("branch-1".into()),
        department_id: None,
        version: 3,
    }
}

fn rfq_binding(target_id: &str) -> RfqEvidenceBinding {
    RfqEvidenceBinding {
        target_id: target_id.into(),
        offer_id: "offer-1".into(),
        expected_version: 3,
        command_id: "command-1".into(),
        attachment_set_ids: vec!["set-2".into()],
    }
}

fn rfq_code(error: &PgTransactionError<erpx_platform_shared_server::public::BusinessError>) -> String {
    match error {
        PgTransactionError::Business(error) => error.code.to_string(),
        PgTransactionError::Persistence(error) => format!("{error:?}"),
    }
}

#[tokio::test]
async fn independent_rfq_binding_rejects_proof_for_other_target() {
    fixture::with_database(2, |pool| async move {
        let mut c = pool.raw().acquire().await.unwrap();
        sqlx::raw_sql(
            "CREATE TABLE attachment_sets(id text primary key,company_id text NOT NULL,\
             target_type text NOT NULL,target_id text NOT NULL,component_kind text NOT NULL,\
             component_ref text,purpose_key text NOT NULL,state text NOT NULL,\
             expected_target_version bigint NOT NULL,policy_version bigint NOT NULL,\
             required_count bigint NOT NULL); \
             CREATE TABLE attachment_links(id text primary key,set_id text NOT NULL,\
             attachment_id text,state text NOT NULL,created_at bigint NOT NULL,\
             bound_at bigint,binding_type text,binding_id text); \
             CREATE TABLE attachments(id text primary key,company_id text NOT NULL,\
             source_state text,checksum_sha256 text,media_type text,bytes bigint); \
             CREATE FUNCTION erpx_files_assert_legacy_writer(text,text) RETURNS boolean \
             LANGUAGE sql AS $$SELECT true$$; \
             INSERT INTO attachment_sets VALUES('set-2','company-1','procurement_rfq',\
             'rfq-2','action','supplier-offer','supplier_quotation','draft',3,1,1); \
             INSERT INTO attachments VALUES('att-2','company-1','available','bb',\
             'application/pdf',12); \
             INSERT INTO attachment_links(id,set_id,attachment_id,state,created_at) \
             VALUES('link-2','set-2','att-2','draft',1)",
        )
        .execute(&mut *c)
        .await
        .unwrap();
        let foreign = PgRfqEvidenceBinding::new_independent(
            rfq_actor(),
            "rfq-1",
            Some(rfq_facts()),
        );
        let binding = rfq_binding("rfq-2");
        assert_eq!(
            rfq_code(&foreign.prepare_evidence_on(&mut c, &binding).await.unwrap_err()),
            "ATTACHMENT_TARGET_NOT_FOUND"
        );
        assert_eq!(
            rfq_code(
                &foreign
                    .stage_evidence_guards_on(&mut c, &binding)
                    .await
                    .unwrap_err()
            ),
            "ATTACHMENT_BINDING_CHANGED"
        );
        let state: String =
            sqlx::query_scalar("SELECT state FROM attachment_sets WHERE id='set-2'")
                .fetch_one(&mut *c)
                .await
                .unwrap();
        assert_eq!(state, "draft");
        let own = PgRfqEvidenceBinding::new_independent(
            rfq_actor(),
            "rfq-2",
            Some(rfq_facts()),
        );
        let prepared = own.prepare_evidence_on(&mut c, &binding).await.unwrap();
        assert_eq!(prepared.target_id, "rfq-2");
        own.stage_evidence_guards_on(&mut c, &prepared).await.unwrap();
    })
    .await;
}
