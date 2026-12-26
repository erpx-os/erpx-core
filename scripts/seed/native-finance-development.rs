//! Disposable native Finance development case. Never installs a service or uses
//! an existing application database; fixture cleanup verifies each database lease.
#[allow(dead_code)]
#[path = "../../tests/support/finance/review-composition.rs"]
mod finance;
#[allow(dead_code)]
#[path = "../../tests/support/runtime/private-session-config.rs"]
mod private_fixture;

use erpx_catalog::Manifest;
use erpx_identity_access_server::public::{SystemAccountClock, SystemAuthenticationSecrets};
use erpx_platform_composition::private_development_api::{
    DevelopmentApiConfiguration, assemble_development_api,
};
use erpx_platform_composition::workflow_install::{MandatoryWorkflowAdmission, load_trust};
use erpx_platform_shared_server::public::CompanyId;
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
        let prepared = finance::setup(system).await;
        prepared.create("development", false).await.expect("finance fixture unavailable");
        let system = &prepared.system;
        // Synthetic reviewer, with a real published scoped workflow role and
        // an active HR engagement. The journal remains created by fixture-a.
        sqlx::raw_sql("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','journal_flow_reviewer','Journal workflow reviewer',false,1,'active');INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','journal_flow_reviewer',1,'[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\",\"workflow.finance_approver\"]','[]','[\"holding\"]','fixture',0);UPDATE assignments SET role='journal_flow_reviewer' WHERE id='finance-fixture-b';INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)VALUES('person-reviewer','fixture-b','company','Reviewer','TH','active','fixture',0,0);INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)VALUES('reviewer-engagement','person-reviewer','company','employee','salaried','active','2020-01-01','Reviewer','THB','fixture',0,0)").execute(system.holdings[0].raw()).await.expect("journal reviewer fixture unavailable");
        // Third synthetic account uses the same fixture credential hash, while
        // all sessions and SSO child credentials still come from normal login.
        sqlx::raw_sql("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") SELECT 'fixture-c','fixture-c','c@example.test',\"emailVerified\",\"createdAt\",\"updatedAt\" FROM \"user\" WHERE id='fixture-b'; INSERT INTO account(id,\"accountId\",\"providerId\",issuer,\"userId\",password,\"createdAt\",\"updatedAt\") SELECT 'fixture-c','fixture-c',\"providerId\",issuer,'fixture-c',password,\"createdAt\",\"updatedAt\" FROM account WHERE id='fixture-b'").execute(system.control.raw()).await.expect("third synthetic account unavailable");
        sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) SELECT 'finance-fixture-c','fixture-c',role,modules_json,company_id,valid_from,valid_until,version,scope_kind FROM assignments WHERE id='finance-fixture-b'").execute(system.holdings[0].raw()).await.expect("third synthetic assignment unavailable");
        sqlx::raw_sql("INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)VALUES('person-reviewer-c','fixture-c','company','Independent reviewer','TH','active','fixture',0,0);INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)VALUES('reviewer-engagement-c','person-reviewer-c','company','employee','salaried','active','2020-01-01','Reviewer','THB','fixture',0,0)").execute(system.holdings[0].raw()).await.expect("third synthetic reviewer unavailable");
        let control = private_fixture::database(&system.control).await;
        let h001 = private_fixture::database(&system.holdings[0]).await;
        let h002 = private_fixture::database(&system.holdings[1]).await;
        let doc = serde_json::json!({
            "version":1,"mode":"development","transport":"direct-loopback","listen":listen,
            "accountHost":"account-dev-erpx.jesadakorn.com","requireEmailVerification":true,
            "passwordWorkers":2,"maximumRequests":16,"requestTimeoutMs":5000,"control":control,
            "holdings":[
                {"holdingId":"h001","slug":"acme","host":"acme.jesadakorn.com","writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":h001},
                {"holdingId":"h002","slug":"northstar","host":"northstar.jesadakorn.com","writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":h002}
            ],"financeJournalReads":[{"holdingId":"h001","companyId":"company"}],"financeJournalCreates":["h001"],"financeJournalEdits":["h001"],"financeJournalPosts":["h001"],"financeJournalReversals":["h001"],"accountBootstrap":true,"financeWorkflowManifest":manifest_arg
        });
        let configuration = DevelopmentApiConfiguration::parse(&doc.to_string()).expect("invalid explicit native case configuration");
        let manifest = serde_json::json!({"version":1,"databases":{
            "CONTROL_DB":doc["control"]["url"], "CONTROL_READ_DB":doc["control"]["url"],
            "HOLDING_H001_DB":doc["holdings"][0]["database"]["url"],"HOLDING_H001_READ_DB":doc["holdings"][0]["database"]["url"],
            "HOLDING_H002_DB":doc["holdings"][1]["database"]["url"],"HOLDING_H002_READ_DB":doc["holdings"][1]["database"]["url"]
        },"slots":[
            {"id":"h001","write":"HOLDING_H001_DB","read":"HOLDING_H001_READ_DB","files":"HOLDING_H001_FILES"},
            {"id":"h002","write":"HOLDING_H002_DB","read":"HOLDING_H002_READ_DB","files":"HOLDING_H002_FILES"}
        ]});
        let mut files = CaseFiles(Vec::new());
        files.0.push(write_private(&dir, "native-api.json", &doc));
        files.0.push(write_private(&dir, "databases.json", &manifest));
        files.0.push(write_private(&dir, "credentials.json", &serde_json::json!({"email":"b@example.test","creatorEmail":"a@example.test","reviewerEmail":"c@example.test","password":finance::account::fixture::PASSWORD,"journalId":"journal-development"})));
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
    }).await;
}
