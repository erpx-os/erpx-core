use crate::{CaseFiles, finance, private_fixture};
use crate::tls::{ACCOUNT_HOST, H001_HOST, H002_HOST};
use erpx_collaboration_server::public::inbox_post_http::{
    CandidateFacts, InboxActor, InboxFieldStatePort, InboxStateInput, InboxStateReceipt,
    InboxVisibilityPort, InboxWriteError, InboxWriteResult, NoticeInput, PgInboxWriteRepository,
    StateChange, change_inbox_state, send_notice_for_actor,
};
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_finance_server::public::sales_invoice_create::{
    SalesInvoiceCreateInput, SalesInvoiceCreateLine,
};
use erpx_platform_composition::collaboration::development_inbox_audience;
use erpx_platform_composition::finance_journal_detail::{
    FinanceJournalDetailService, FinanceJournalReadConfiguration,
};
use erpx_platform_composition::finance_journal_review::FinanceJournalEnvironment;
use erpx_platform_runtime_server::public::postgres::{
    MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind, HoldingId};
use sqlx::PgConnection;
use std::{
    fs,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

type InboxSeedFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = InboxWriteResult<T>> + Send + 'a>>;
fn inbox_notice_unavailable() -> InboxWriteError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INBOX_NOTICE_SEED_UNAVAILABLE",
        "Native inbox notice seed port unavailable.",
    )
    .into()
}
struct InboxNoticeVisibility;
struct InboxNoticeField;
impl InboxVisibilityPort for InboxNoticeVisibility {
    fn staff_visible<'a>(
        &'a mut self,
        _connection: Option<&'a mut PgConnection>,
        _actor: &'a InboxActor,
        _candidate: &'a CandidateFacts,
    ) -> InboxSeedFuture<'a, bool> {
        Box::pin(async move { Err(inbox_notice_unavailable()) })
    }
}
impl InboxFieldStatePort for InboxNoticeField {
    fn change_field_state<'a>(
        &'a mut self,
        _connection: Option<&'a mut PgConnection>,
        _actor: &'a InboxActor,
        _id: &'a str,
        _state: InboxStateInput,
        _key: &'a str,
    ) -> InboxSeedFuture<'a, InboxStateReceipt> {
        Box::pin(async move { Err(inbox_notice_unavailable()) })
    }
}

pub(crate) async fn run(listen: String, dir: PathBuf, manifest_arg: String) {
    let direct_tls = std::env::var("ERPX_NATIVE_INBOX_NOTICE_CASE").is_ok_and(|value| value == "1")
        && std::env::var("ERPX_NATIVE_TLS_LISTENER").is_ok_and(|value| value == "1")
        && std::env::var("ERPX_DEV_WEB_BUNDLE_DIR").is_ok_and(|value| !value.is_empty());
    let tls = if direct_tls {
        let mut files = CaseFiles(Vec::new());
        let hosts = [
            ACCOUNT_HOST.to_owned(),
            H001_HOST.to_owned(),
            H002_HOST.to_owned(),
        ];
        let address: SocketAddr = listen.parse().expect("native TLS listen address invalid");
        let (listener, fingerprint, spki_fingerprint) =
            crate::tls::tls_listener(&dir, &mut files, &hosts, address).await;
        Some((listener, fingerprint, spki_fingerprint, files))
    } else {
        None
    };
    finance::account::with_system(move |system| async move {
        let now = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).expect("wall clock unavailable").as_millis()).expect("wall clock invalid");
        system.scenario.clock.0.store(now, Ordering::SeqCst);
        let mut template_lease: Option<String> = None;
        if std::env::var("ERPX_NATIVE_PEOPLE_TEMPLATE_CASE").is_ok_and(|value| value == "1") {
            let control = private_fixture::database(&system.control).await;
            let _ = private_fixture::database(&system.holdings[0]).await;
            let _ = private_fixture::database(&system.holdings[1]).await;
            let token = control["leaseToken"]
                .as_str()
                .expect("native people template lease token unavailable");
            assert!(
                token.len() == 32
                    && token
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "native people template lease token invalid"
            );
            template_lease = Some(format!("erpx_dev_rust_{token}"));
        }
        let mut billing_lease: Option<String> = None;
        if std::env::var("ERPX_NATIVE_BILLING_REVISE_CASE").is_ok_and(|value| value == "1") {
            let control = private_fixture::database(&system.control).await;
            let _ = private_fixture::database(&system.holdings[0]).await;
            let _ = private_fixture::database(&system.holdings[1]).await;
            let token = control["leaseToken"]
                .as_str()
                .expect("native billing revise lease token unavailable");
            assert!(
                token.len() == 32
                    && token
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "native billing revise lease token invalid"
            );
            billing_lease = Some(format!("erpx_dev_rust_{token}"));
        }
        let inbox_notice = std::env::var("ERPX_NATIVE_INBOX_NOTICE_CASE").is_ok_and(|value| value == "1");
        let prepared = finance::setup(system).await;
        prepared.create("development", false).await.expect("finance fixture unavailable");
        let mut draft_invoice: Option<String> = None;
        if std::env::var("ERPX_NATIVE_FINANCE_DRAFT_INVOICE").is_ok_and(|value| value == "1") {
            let pool = &prepared.system.holdings[0];
            let database: String = sqlx::query_scalar("SELECT current_database()")
                .fetch_one(pool.raw())
                .await
                .expect("native draft invoice database unavailable");
            assert!(
                database
                    .strip_prefix("erpx_dev_rust_")
                    .is_some_and(|token| token.len() == 32
                        && token.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))),
                "native draft invoice requires an isolated erpx_dev_rust_ test lease"
            );
            sqlx::raw_sql("INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES('ar','company','chart','1100','Trade receivables','asset','THB',1,'receivable','active',1,0,0),('vat','company','chart','2200','Output VAT','liability','THB',0,'none','active',1,0,0) ON CONFLICT DO NOTHING;UPDATE finance_accounts SET currency='THB' WHERE company_id='company' AND id='sales';INSERT INTO finance_sales_defaults(id,company_id,chart_id,currency,receivable_account_id,revenue_account_id,tax_account_id,status,reason,created_by,reviewed_by,review_reason,version,created_at,updated_at)VALUES('sales-defaults-1','company','chart','THB','ar','sales','vat','approved','Approved sales accounts for native invoice editing','fixture-a','fixture-b','Independent review of the sales accounts',1,0,0) ON CONFLICT DO NOTHING;INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES('development-customer','company','customer','DEV-C1','Development customer','THB','active',1,0,0) ON CONFLICT DO NOTHING;")
                .execute(pool.raw())
                .await
                .expect("native draft invoice master data unavailable");
            let selection = prepared.maker_selection.clone();
            let created = FinanceJournalDetailService::new(
                prepared.authorizer.clone(),
                FinanceJournalReadConfiguration::new(
                    FinanceJournalEnvironment::Development,
                    HoldingId::new("h001").expect("native draft invoice holding invalid"),
                    CompanyId::new("company").expect("native draft invoice company invalid"),
                    Arc::new(
                        current_package_catalogue()
                            .expect("native draft invoice catalogue unavailable"),
                    ),
                )
                .expect("native draft invoice configuration invalid"),
                prepared.system.scenario.clock.clone(),
            )
            .create_sales_invoice(
                "acme.example.test",
                prepared.maker.clone(),
                move || Ok(selection),
                CommandKey::new("native-draft-invoice-0001")
                    .expect("native draft invoice command key invalid"),
                SalesInvoiceCreateInput {
                    party_id: "development-customer".into(),
                    invoice_date: "2026-01-02".into(),
                    due_date: "2026-01-31".into(),
                    currency: "THB".into(),
                    completion_confirmed: true,
                    completion_note: "Customer accepted the completed installation".into(),
                    lines: vec![
                        SalesInvoiceCreateLine {
                            description: "Installation".into(),
                            quantity: "2".into(),
                            unit_price: "100.00".into(),
                            tax_bps: 700,
                        },
                        SalesInvoiceCreateLine {
                            description: "On-site training".into(),
                            quantity: "1.5".into(),
                            unit_price: "80.00".into(),
                            tax_bps: 700,
                        },
                    ],
                },
            )
            .await
            .expect("native draft invoice unavailable");
            draft_invoice = Some(created.data.id.clone());
        }
        let system = &prepared.system;
        sqlx::raw_sql("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','journal_flow_reviewer','Journal workflow reviewer',false,1,'active');INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','journal_flow_reviewer',1,'[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\",\"workflow.finance_approver\"]','[]','[\"holding\"]','fixture',0);UPDATE assignments SET role='journal_flow_reviewer' WHERE id='finance-fixture-b';INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)VALUES('person-reviewer','fixture-b','company','Reviewer','TH','active','fixture',0,0);INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)VALUES('reviewer-engagement','person-reviewer','company','employee','salaried','active','2020-01-01','Reviewer','THB','fixture',0,0)").execute(system.holdings[0].raw()).await.expect("journal reviewer fixture unavailable");
        sqlx::raw_sql("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") SELECT 'fixture-c','fixture-c','c@example.test',\"emailVerified\",\"createdAt\",\"updatedAt\" FROM \"user\" WHERE id='fixture-b'; INSERT INTO account(id,\"accountId\",\"providerId\",issuer,\"userId\",password,\"createdAt\",\"updatedAt\") SELECT 'fixture-c','fixture-c',\"providerId\",issuer,'fixture-c',password,\"createdAt\",\"updatedAt\" FROM account WHERE id='fixture-b'").execute(system.control.raw()).await.expect("third synthetic account unavailable");
        sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) SELECT 'finance-fixture-c','fixture-c',role,modules_json,company_id,valid_from,valid_until,version,scope_kind FROM assignments WHERE id='finance-fixture-b'").execute(system.holdings[0].raw()).await.expect("third synthetic assignment unavailable");
        sqlx::raw_sql("INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)VALUES('person-reviewer-c','fixture-c','company','Independent reviewer','TH','active','fixture',0,0);INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)VALUES('reviewer-engagement-c','person-reviewer-c','company','employee','salaried','active','2020-01-01','Reviewer','THB','fixture',0,0)").execute(system.holdings[0].raw()).await.expect("third synthetic reviewer unavailable");
        if template_lease.is_some() {
            let mut tx = system.control.raw().begin().await.expect("native people template identity transaction unavailable");
            let fresh: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id='fixture-b') AND EXISTS(SELECT 1 FROM account WHERE id='fixture-b') AND NOT EXISTS(SELECT 1 FROM \"user\" WHERE id='fixture-people-template') AND NOT EXISTS(SELECT 1 FROM account WHERE id='fixture-people-template')").fetch_one(&mut *tx).await.expect("native people template identity source unavailable");
            assert!(fresh, "native people template case requires a fresh synthetic identity on an isolated lease");
            assert_eq!(
                sqlx::raw_sql("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") SELECT 'fixture-people-template','fixture-people-template','people-template@example.test',\"emailVerified\",\"createdAt\",\"updatedAt\" FROM \"user\" WHERE id='fixture-b'")
                    .execute(&mut *tx)
                    .await
                    .expect("native people template user unavailable")
                    .rows_affected(),
                1
            );
            assert_eq!(
                sqlx::raw_sql("INSERT INTO account(id,\"accountId\",\"providerId\",issuer,\"userId\",password,\"createdAt\",\"updatedAt\") SELECT 'fixture-people-template','fixture-people-template',\"providerId\",issuer,'fixture-people-template',password,\"createdAt\",\"updatedAt\" FROM account WHERE id='fixture-b'")
                    .execute(&mut *tx)
                    .await
                    .expect("native people template account unavailable")
                    .rows_affected(),
                1
            );
            tx.commit().await.expect("native people template identity commit unavailable");
            let mut tx = system.holdings[0].raw().begin().await.expect("native people template holding transaction unavailable");
            let ready: bool = sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM iam_roles WHERE company_id='*' AND id='custom_people_template') AND NOT EXISTS(SELECT 1 FROM assignments WHERE id='people-template-fixture' OR user_id='fixture-people-template')").fetch_one(&mut *tx).await.expect("native people template holding source unavailable");
            assert!(ready, "native people template case requires a fresh narrow role and holding assignment on an isolated lease");
            sqlx::raw_sql("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','custom_people_template','Synthetic people template publisher',false,1,'active');INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_people_template',1,'[\"iam.roles.manage\",\"organization.manage\"]','[]','[\"holding\"]','synthetic-fixture',0)").execute(&mut *tx).await.expect("native people template role unavailable");
            assert_eq!(sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)VALUES('people-template-fixture','fixture-people-template','custom_people_template','[\"people_payroll\"]','company',$1,$2,3,'holding')").bind(now - 1000).bind(now + 365 * 86_400_000).execute(&mut *tx).await.expect("native people template assignment unavailable").rows_affected(), 1);
            let narrow: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id='*' AND r.id='custom_people_template' AND r.status='active' AND v.permissions_json @> '[\"iam.roles.manage\",\"organization.manage\"]'::jsonb AND jsonb_array_length(v.permissions_json)=2 AND v.scopes_json='[\"holding\"]'::jsonb AND v.grantable_json='[]'::jsonb) AND iam_assignment_active('people-template-fixture',$1)").bind(now).fetch_one(&mut *tx).await.expect("native people template narrow role probe unavailable");
            assert!(narrow, "native people template case requires exactly the two template permissions at holding scope and an active assignment");
            tx.commit().await.expect("native people template holding commit unavailable");
        }
        if billing_lease.is_some() {
            let mut tx = system
                .control
                .raw()
                .begin()
                .await
                .expect("native billing platform admin transaction unavailable");
            let fresh: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id='fixture-b') AND EXISTS(SELECT 1 FROM account WHERE id='fixture-b') AND NOT EXISTS(SELECT 1 FROM \"user\" WHERE id='fixture-platform-admin') AND NOT EXISTS(SELECT 1 FROM platform_assignments WHERE id='fixture-platform-admin-assignment' OR user_id='fixture-platform-admin') AND NOT EXISTS(SELECT 1 FROM iam_members WHERE company_id='platform' AND user_id='fixture-platform-admin')")
                .fetch_one(&mut *tx)
                .await
                .expect("native billing platform admin source unavailable");
            assert!(
                fresh,
                "native billing platform admin requires a fresh synthetic identity on an isolated lease"
            );
            sqlx::raw_sql("INSERT INTO billing_plans(id,revision,name,support_satang,effective_month,created_at)VALUES('infrastructure',1,'Infrastructure Only',0,'2026-01',0),('standard',1,'Standard Support',50000,'2026-01',0),('priority',1,'Priority Support',150000,'2026-01',0) ON CONFLICT(id,revision) DO NOTHING;INSERT INTO billing_accounts(holding_id,version,customer_id,payment_mode,created_at)VALUES('h001',0,'customer-1','manual',0) ON CONFLICT(holding_id) DO NOTHING;")
                .execute(&mut *tx)
                .await
                .expect("native billing revise case master data unavailable");
            assert_eq!(
                sqlx::raw_sql("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") SELECT 'fixture-platform-admin','fixture-platform-admin','platform-admin@example.test',\"emailVerified\",\"createdAt\",\"updatedAt\" FROM \"user\" WHERE id='fixture-b'")
                    .execute(&mut *tx)
                    .await
                    .expect("native billing platform admin user unavailable")
                    .rows_affected(),
                1
            );
            assert_eq!(
                sqlx::raw_sql("INSERT INTO account(id,\"accountId\",\"providerId\",issuer,\"userId\",password,\"createdAt\",\"updatedAt\") SELECT 'fixture-platform-admin','fixture-platform-admin',\"providerId\",issuer,'fixture-platform-admin',password,\"createdAt\",\"updatedAt\" FROM account WHERE id='fixture-b'")
                    .execute(&mut *tx)
                    .await
                    .expect("native billing platform admin account unavailable")
                    .rows_affected(),
                1
            );
            assert_eq!(
                sqlx::raw_sql("INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version)VALUES('platform','fixture-platform-admin','fixture-platform-admin','active','local',1)")
                    .execute(&mut *tx)
                    .await
                    .expect("native billing platform admin member unavailable")
                    .rows_affected(),
                1
            );
            sqlx::query("INSERT INTO platform_assignments(id,user_id,role,modules_json,valid_from,valid_until,parent_id,source,source_id,version) VALUES('fixture-platform-admin-assignment','fixture-platform-admin','platform_admin','[]',$1,$2,NULL,'manual',NULL,1)")
                .bind(now - 1000)
                .bind(now + 365 * 86_400_000)
                .execute(&mut *tx)
                .await
                .expect("native billing platform admin assignment unavailable");
            let active: bool = sqlx::query_scalar("SELECT iam_principal_active('fixture-platform-admin','platform',$1) AND iam_assignment_active('fixture-platform-admin-assignment',$1)")
                .bind(now)
                .fetch_one(&mut *tx)
                .await
                .expect("native billing platform admin strict predicates unavailable");
            assert!(active, "native billing platform admin requires an active platform principal and root assignment on an isolated lease");
            tx.commit()
                .await
                .expect("native billing platform admin commit unavailable");
            let mut tx = system.holdings[0].raw().begin().await.expect("native billing holding assignment transaction unavailable");
            let ready: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id='*' AND r.id='holding_owner' AND r.status='active' AND v.permissions_json @> '[\"commerce.read\",\"records.read\"]'::jsonb AND v.scopes_json @> '[\"holding\"]'::jsonb) AND NOT EXISTS(SELECT 1 FROM assignments WHERE id='fixture-platform-admin-holding-assignment' OR user_id='fixture-platform-admin')").fetch_one(&mut *tx).await.expect("native billing holding assignment source unavailable");
            assert!(ready, "native billing revise case requires the published holding_owner revision with commerce.read and records.read and a fresh holding assignment on an isolated lease");
            assert_eq!(sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)VALUES('fixture-platform-admin-holding-assignment','fixture-platform-admin','holding_owner','[\"commercial\",\"billing\"]','company',$1,$2,3,'holding')").bind(now - 1000).bind(now + 365 * 86_400_000).execute(&mut *tx).await.expect("native billing holding assignment unavailable").rows_affected(), 1);
            tx.commit().await.expect("native billing holding assignment commit unavailable");
        }
        if inbox_notice {
            let database: String = sqlx::query_scalar("SELECT current_database()")
                .fetch_one(system.holdings[0].raw())
                .await
                .expect("native inbox notice database unavailable");
            assert!(
                database
                    .strip_prefix("erpx_dev_rust_")
                    .is_some_and(|token| token.len() == 32
                        && token.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))),
                "native inbox notice requires an isolated erpx_dev_rust_ test lease"
            );
            let mut tx = system.holdings[0].raw().begin().await.expect("native inbox notice transaction unavailable");
            let existing: i32 = sqlx::query_scalar("SELECT count(*)::int n FROM inbox_deliveries WHERE company_id='company' AND user_id='fixture-b'")
                .fetch_one(&mut *tx)
                .await
                .expect("native inbox notice precondition unavailable");
            assert!(existing == 0, "native inbox notice case requires a fresh holding with zero deliveries for fixture-b");
            let sender = InboxActor {
                company_id: "company".into(),
                user_id: "fixture-a".into(),
                role: "custom_finance_review".into(),
                branch_id: None,
                department_id: None,
                can_broadcast: false,
                assignment_id: "finance-fixture-a".into(),
            };
            let recipient = InboxActor {
                company_id: "company".into(),
                user_id: "fixture-b".into(),
                role: "journal_flow_reviewer".into(),
                branch_id: None,
                department_id: None,
                can_broadcast: false,
                assignment_id: "finance-fixture-b".into(),
            };
            let mut repository = PgInboxWriteRepository::new(development_inbox_audience());
            send_notice_for_actor(
                Some(&mut *tx),
                &mut repository,
                &sender,
                &NoticeInput {
                    title: "Approve the March payroll run".into(),
                    body: "March payroll run approval requested.".into(),
                    recipients: vec!["fixture-b".into()],
                    audience: None,
                },
                "native-inbox-payroll",
                now + 1,
            )
            .await
            .expect("native inbox payroll notice unavailable");
            send_notice_for_actor(
                Some(&mut *tx),
                &mut repository,
                &sender,
                &NoticeInput {
                    title: "Issue invoice INV-1".into(),
                    body: "Invoice INV-1 issued.".into(),
                    recipients: vec!["fixture-b".into()],
                    audience: None,
                },
                "native-inbox-invoice",
                now,
            )
            .await
            .expect("native inbox invoice notice unavailable");
            let mut visibility = InboxNoticeVisibility;
            let mut field = InboxNoticeField;
            change_inbox_state(
                Some(&mut *tx),
                &mut repository,
                &mut visibility,
                &mut field,
                StateChange {
                    actor: &recipient,
                    id: "notice-event-notice-native-inbox-invoice-fixture-b",
                    state: InboxStateInput { read: Some(true), archived: None },
                    key: "native-inbox-invoice-read",
                    now,
                },
            )
            .await
            .expect("native inbox invoice notice read marking unavailable");
            tx.commit().await.expect("native inbox notice commit unavailable");
        }
        let control = private_fixture::database(&system.control).await;
        let h001 = private_fixture::database(&system.holdings[0]).await;
        let h002 = private_fixture::database(&system.holdings[1]).await;
        let mut doc = serde_json::json!({
            "version":1,"mode":"development","transport":"direct-loopback","listen":listen,
            "accountHost":ACCOUNT_HOST,"requireEmailVerification":true,
            "passwordWorkers":2,"maximumRequests":16,"requestTimeoutMs":5000,"control":control,
            "holdings":[
                {"holdingId":"h001","slug":"acme","host":H001_HOST,"writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":h001},
                {"holdingId":"h002","slug":"northstar","host":H002_HOST,"writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":h002}
            ],"financeJournalReads":[{"holdingId":"h001","companyId":"company"}],"financeJournalCreates":["h001"],"financeJournalEdits":["h001"],"financeJournalPosts":["h001"],"financeJournalReversals":["h001"],"accountBootstrap":true,"financeWorkflowManifest":manifest_arg
        });
        if draft_invoice.is_some() {
            doc["financeFieldServiceInvoiceReads"] = serde_json::json!(["h001"]);
        }
        let web_bundle_dir = if draft_invoice.is_some() || billing_lease.is_some() || template_lease.is_some() || inbox_notice {
            std::env::var("ERPX_DEV_WEB_BUNDLE_DIR").ok()
        } else {
            None
        };
        if let Some(web_bundle_dir) = web_bundle_dir {
            if !web_bundle_dir.is_empty() {
                let bundle = PathBuf::from(&web_bundle_dir);
                assert!(bundle.is_absolute(), "web bundle directory must be absolute");
                assert!(
                    bundle.components().all(|component| matches!(
                        component,
                        std::path::Component::Normal(_)
                            | std::path::Component::RootDir
                            | std::path::Component::Prefix(_)
                    )),
                    "web bundle directory must not contain relative segments"
                );
                let meta = fs::symlink_metadata(&bundle).expect("web bundle directory required");
                assert!(
                    meta.is_dir() && !meta.file_type().is_symlink(),
                    "web bundle directory must be a non-symlink directory"
                );
                doc["webBundleDir"] = web_bundle_dir.into();
            }
        }
        if draft_invoice.is_some() || billing_lease.is_some() || template_lease.is_some() || inbox_notice {
            finance::account::database::with_database_scoped(3, "control_read_db", move |control_read| async move {
            finance::account::database::with_database_scoped(3, "h001_read_db", move |h001_read| async move {
            finance::account::database::with_database_scoped(3, "h002_read_db", move |h002_read| async move {
                let control_files = load_migrations(finance::account::fixture::migration_root(), MigrationTrack::ControlRead).await.expect("native control read migrations unavailable");
                migrate_database(&control_read, MigrationTrack::ControlRead, &control_files).await.expect("native control read migration unavailable");
                let holding_files = load_migrations(finance::account::fixture::migration_root(), MigrationTrack::HoldingRead).await.expect("native holding read migrations unavailable");
                migrate_database(&h001_read, MigrationTrack::HoldingRead, &holding_files).await.expect("native h001 read migration unavailable");
                migrate_database(&h002_read, MigrationTrack::HoldingRead, &holding_files).await.expect("native h002 read migration unavailable");
                let reads = [
                    Some(private_fixture::scoped(&control_read, "control_read_db").await["url"].as_str().expect("native control read lease unavailable").to_owned()),
                    Some(private_fixture::scoped(&h001_read, "h001_read_db").await["url"].as_str().expect("native h001 read lease unavailable").to_owned()),
                    Some(private_fixture::scoped(&h002_read, "h002_read_db").await["url"].as_str().expect("native h002 read lease unavailable").to_owned()),
                ];
                crate::serve::serve(dir, doc, draft_invoice, billing_lease, template_lease, reads, tls).await;
            }).await;
            }).await;
            }).await;
        } else {
            crate::serve::serve(dir, doc, draft_invoice, billing_lease, template_lease, [None, None, None], tls).await;
        }
    }).await;
}
