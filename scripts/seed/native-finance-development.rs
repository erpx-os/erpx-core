//! Disposable native Finance development case. Never installs a service or uses
//! an existing application database; fixture cleanup verifies each database lease.
#[allow(dead_code)]
#[path = "../../tests/support/finance/review-composition.rs"]
mod finance;
#[allow(dead_code)]
#[path = "../../tests/support/runtime/private-session-config.rs"]
mod private_fixture;

use erpx_catalog::Manifest;
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_finance_server::public::sales_invoice_create::{
    SalesInvoiceCreateInput, SalesInvoiceCreateLine,
};
use erpx_identity_access_server::public::{SystemAccountClock, SystemAuthenticationSecrets};
use erpx_platform_composition::finance_journal_detail::{
    FinanceJournalDetailService, FinanceJournalReadConfiguration,
};
use erpx_platform_composition::finance_journal_review::FinanceJournalEnvironment;
use erpx_platform_composition::private_development_api::{
    DevelopmentApiConfiguration, assemble_development_api,
};
use erpx_platform_composition::workflow_install::{MandatoryWorkflowAdmission, load_trust};
use erpx_platform_runtime_server::public::postgres::{
    MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{CommandKey, CompanyId, HoldingId};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, atomic::Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

fn write_private(dir: &Path, name: &str, value: &serde_json::Value) -> PathBuf {
    let path = dir.join(name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .expect("private case file creation failed");
    serde_json::to_writer(&mut file, value).expect("private case file encoding failed");
    file.write_all(b"\n")
        .expect("private case file write failed");
    path
}
struct CaseFiles(Vec<PathBuf>);
impl Drop for CaseFiles {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}
async fn serve(
    dir: PathBuf,
    doc: serde_json::Value,
    draft: Option<String>,
    lease: Option<String>,
    template_lease: Option<String>,
    reads: [Option<String>; 3],
) {
    let configuration =
        DevelopmentApiConfiguration::parse(&doc.to_string()).expect("invalid explicit native case configuration");
    let isolated = reads.iter().all(Option::is_some);
    let [control_read, h001_read, h002_read] = reads;
    let control_read = control_read.map_or_else(|| doc["control"]["url"].clone(), serde_json::Value::String);
    let h001_read = h001_read.map_or_else(|| doc["holdings"][0]["database"]["url"].clone(), serde_json::Value::String);
    let h002_read = h002_read.map_or_else(|| doc["holdings"][1]["database"]["url"].clone(), serde_json::Value::String);
    if isolated {
        assert!(
            control_read != doc["control"]["url"]
                && h001_read != doc["holdings"][0]["database"]["url"]
                && h002_read != doc["holdings"][1]["database"]["url"]
                && control_read != h001_read
                && control_read != h002_read
                && h001_read != h002_read,
            "native read databases must be distinct leased databases"
        );
    }
    let manifest = serde_json::json!({"version":1,"databases":{
        "CONTROL_DB":doc["control"]["url"], "CONTROL_READ_DB":control_read,
        "HOLDING_H001_DB":doc["holdings"][0]["database"]["url"],"HOLDING_H001_READ_DB":h001_read,
        "HOLDING_H002_DB":doc["holdings"][1]["database"]["url"],"HOLDING_H002_READ_DB":h002_read
    },"slots":[
        {"id":"h001","write":"HOLDING_H001_DB","read":"HOLDING_H001_READ_DB","files":"HOLDING_H001_FILES"},
        {"id":"h002","write":"HOLDING_H002_DB","read":"HOLDING_H002_READ_DB","files":"HOLDING_H002_FILES"}
    ]});
    let mut files = CaseFiles(Vec::new());
    files.0.push(write_private(&dir, "native-api.json", &doc));
    files.0.push(write_private(&dir, "databases.json", &manifest));
    let mut credentials = serde_json::json!({"email":"b@example.test","creatorEmail":"a@example.test","reviewerEmail":"c@example.test","password":finance::account::fixture::PASSWORD,"journalId":"journal-development"});
    if let Some(invoice) = &draft {
        credentials["draftInvoiceId"] = serde_json::Value::String(invoice.clone());
        credentials["draftCustomerId"] = serde_json::json!("development-customer");
    }
    if let Some(lease) = &lease {
        credentials["lease"] = serde_json::json!(lease);
        credentials["actorEmail"] = serde_json::json!("platform-admin@example.test");
        credentials["platformAdminEmail"] = serde_json::json!("platform-admin@example.test");
        credentials["platformAdminAssignmentId"] =
            serde_json::json!("fixture-platform-admin-assignment");
        credentials["planId"] = serde_json::json!("standard");
        credentials["supportSatang"] = serde_json::json!(50000);
        credentials["reason"] = serde_json::json!("Synthetic billing revise lease proof");
    }
    if let Some(lease) = &template_lease {
        credentials["creatorEmail"] = serde_json::json!("people-template@example.test");
        credentials["email"] = serde_json::json!("people-template@example.test");
        credentials["templateEmail"] = serde_json::json!("people-template@example.test");
        credentials["templateAssignmentId"] = serde_json::json!("people-template-fixture");
        credentials["templateId"] = serde_json::json!("1937e001-1937-4000-8000-000000001937");
        credentials["templateName"] = serde_json::json!("Template1937 Standard");
    }
    files.0.push(write_private(&dir, "credentials.json", &credentials));
    let runtime = assemble_development_api(configuration, Arc::new(SystemAccountClock), Arc::new(SystemAuthenticationSecrets)).await.expect("native case assembly failed");
    let listener = tokio::net::TcpListener::bind(runtime.listen_address()).await.expect("private case listener unavailable");
    println!("{}", dir.join("databases.json").display());
    println!("READY");
    let (stop, stopped) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || { let _ = std::io::stdin().read(&mut [0u8; 1]); let _ = stop.send(()); });
    let server = axum::serve(listener, runtime.router()).with_graceful_shutdown(async move {
        tokio::select! { _ = stopped => (), _ = tokio::signal::ctrl_c() => () }
    });
    let result = server.await;
    runtime.close().await;
    drop(files);
    result.expect("private case listener failed");
}
const CHILD_ENV: &str = "ERPX_NATIVE_FINANCE_DEVELOPMENT_CHILD";
fn verify(trust_path: &Path, manifest_file: &Path, company: &CompanyId) {
    let trust = load_trust(trust_path).unwrap_or_else(|error| {
        panic!(
            "ARCH-05 canonical signer absent: ERPX_CATALOG_TRUST_CONFIG snapshot rejected: {}",
            error.code
        )
    });
    let raw = fs::read_to_string(manifest_file).unwrap_or_else(|_| {
        panic!("ARCH-05 canonical signer absent: signed finance manifest unreadable")
    });
    let manifest = Manifest::from_json(&raw).unwrap_or_else(|_| {
        panic!("ARCH-05 canonical signer absent: signed finance manifest invalid")
    });
    MandatoryWorkflowAdmission::from_verified_manifest(&trust, &manifest, company)
        .unwrap_or_else(|error| {
            panic!("ARCH-05 canonical signer absent: signed finance manifest rejected for company company: {}", error.code)
        });
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert!(
        args.len() == 3 || args.len() == 4,
        "usage: native-finance-development ABSOLUTE_PRIVATE_CASE_DIR LOOPBACK_LISTEN [ABSOLUTE_SIGNED_FINANCE_MANIFEST]"
    );
    let dir = PathBuf::from(&args[1]);
    assert!(
        dir.is_absolute(),
        "absolute private case directory required"
    );
    let meta = fs::symlink_metadata(&dir).expect("private case directory required");
    assert!(
        meta.is_dir() && !meta.file_type().is_symlink() && meta.permissions().mode() & 0o077 == 0,
        "private case directory required"
    );
    let dir = dir.canonicalize().expect("private case directory required");
    let listen = args[2].clone();
    let company = CompanyId::new("company").expect("finance company id invalid");
    let trust_env = erpx_platform_composition::catalog_verify::TRUST_ENV;
    let manifest_file = if std::env::var(CHILD_ENV).is_ok_and(|value| value == "1") {
        let trust_path = std::env::var(trust_env).unwrap_or_default();
        let manifest_env =
            std::env::var(finance::FINANCE_WORKFLOW_MANIFEST_ENV).unwrap_or_default();
        if trust_path.is_empty() || manifest_env.is_empty() {
            panic!(
                "ARCH-05 canonical signer absent: ERPX_CATALOG_TRUST_CONFIG and ERPX_FINANCE_WORKFLOW_MANIFEST must be set together by the launcher child stage; partial trust configuration refused"
            );
        }
        let manifest_file = if let Some(manifest_arg) = args.get(3) {
            let manifest_file = PathBuf::from(manifest_arg.as_str());
            if !manifest_file.is_absolute() {
                panic!(
                    "ARCH-05 canonical signer absent: absolute signed finance manifest path argument required; no insecure fallback"
                );
            }
            if manifest_env != manifest_file.display().to_string() {
                panic!(
                    "ARCH-05 canonical signer absent: ERPX_FINANCE_WORKFLOW_MANIFEST must match the signed finance manifest argument; partial trust configuration refused"
                );
            }
            manifest_file
        } else {
            PathBuf::from(manifest_env)
        };
        verify(Path::new(&trust_path), &manifest_file, &company);
        manifest_file
    } else {
        let (resolved_manifest, resolved_trust, anchor_files) = if let Some(manifest_arg) =
            args.get(3)
        {
            let manifest_file = PathBuf::from(manifest_arg.as_str());
            if !manifest_file.is_absolute() {
                panic!(
                    "ARCH-05 canonical signer absent: absolute signed finance manifest path argument required; no insecure fallback"
                );
            }
            let trust_path = std::env::var(trust_env).unwrap_or_default();
            if trust_path.is_empty() {
                panic!(
                    "ARCH-05 canonical signer absent: ERPX_CATALOG_TRUST_CONFIG unset or empty; supply a fresh trust snapshot pinning publisher ERPX owner finance-team product finance"
                );
            }
            (manifest_file, PathBuf::from(trust_path), Vec::new())
        } else {
            let trust_path = std::env::var(trust_env).unwrap_or_default();
            let manifest_path =
                std::env::var(finance::FINANCE_WORKFLOW_MANIFEST_ENV).unwrap_or_default();
            if !trust_path.is_empty() || !manifest_path.is_empty() {
                panic!(
                    "ARCH-05 canonical signer absent: two-argument local seed refuses pre-set ERPX_CATALOG_TRUST_CONFIG or ERPX_FINANCE_WORKFLOW_MANIFEST; unset both for local anchor generation or pass a signed manifest argument"
                );
            }
            let (manifest_json, trust_json) = finance::local_workflow_anchor(&company);
            let manifest_file =
                write_private(&dir, "finance-workflow-manifest.json", &manifest_json);
            let trust_file = write_private(&dir, "finance-workflow-trust.json", &trust_json);
            (
                manifest_file.clone(),
                trust_file.clone(),
                vec![manifest_file, trust_file],
            )
        };
        verify(Path::new(&resolved_trust), &resolved_manifest, &company);
        let status = Command::new(&args[0])
            .args(&args[1..])
            .env(trust_env, &resolved_trust)
            .env(finance::FINANCE_WORKFLOW_MANIFEST_ENV, &resolved_manifest)
            .env(CHILD_ENV, "1")
            .status();
        for file in &anchor_files {
            let _ = fs::remove_file(file);
        }
        std::process::exit(
            status
                .expect("native finance child spawn failed")
                .code()
                .unwrap_or(1),
        )
    };
    let manifest_arg = manifest_file.display().to_string();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("native case runtime unavailable");
    runtime.block_on(run(listen, dir, manifest_arg));
}
async fn run(listen: String, dir: PathBuf, manifest_arg: String) {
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
        // Synthetic reviewer, with a real published scoped workflow role and
        // an active HR engagement. The journal remains created by fixture-a.
        sqlx::raw_sql("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','journal_flow_reviewer','Journal workflow reviewer',false,1,'active');INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','journal_flow_reviewer',1,'[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\",\"workflow.finance_approver\"]','[]','[\"holding\"]','fixture',0);UPDATE assignments SET role='journal_flow_reviewer' WHERE id='finance-fixture-b';INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)VALUES('person-reviewer','fixture-b','company','Reviewer','TH','active','fixture',0,0);INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)VALUES('reviewer-engagement','person-reviewer','company','employee','salaried','active','2020-01-01','Reviewer','THB','fixture',0,0)").execute(system.holdings[0].raw()).await.expect("journal reviewer fixture unavailable");
        // Third synthetic account uses the same fixture credential hash, while
        // all sessions and SSO child credentials still come from normal login.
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
        let control = private_fixture::database(&system.control).await;
        let h001 = private_fixture::database(&system.holdings[0]).await;
        let h002 = private_fixture::database(&system.holdings[1]).await;
        let mut doc = serde_json::json!({
            "version":1,"mode":"development","transport":"direct-loopback","listen":listen,
            "accountHost":"account-dev-erpx.jesadakorn.com","requireEmailVerification":true,
            "passwordWorkers":2,"maximumRequests":16,"requestTimeoutMs":5000,"control":control,
            "holdings":[
                {"holdingId":"h001","slug":"acme","host":"acme.jesadakorn.com","writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":h001},
                {"holdingId":"h002","slug":"northstar","host":"northstar.jesadakorn.com","writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":h002}
            ],"financeJournalReads":[{"holdingId":"h001","companyId":"company"}],"financeJournalCreates":["h001"],"financeJournalEdits":["h001"],"financeJournalPosts":["h001"],"financeJournalReversals":["h001"],"accountBootstrap":true,"financeWorkflowManifest":manifest_arg
        });
        if draft_invoice.is_some() {
            doc["financeFieldServiceInvoiceReads"] = serde_json::json!(["h001"]);
        }
        let web_bundle_dir = if draft_invoice.is_some() || billing_lease.is_some() || template_lease.is_some() {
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
        if draft_invoice.is_some() || billing_lease.is_some() || template_lease.is_some() {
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
                serve(dir, doc, draft_invoice, billing_lease, template_lease, reads).await;
            }).await;
            }).await;
            }).await;
        } else {
            serve(dir, doc, draft_invoice, billing_lease, template_lease, [None, None, None]).await;
        }
    }).await;
}
