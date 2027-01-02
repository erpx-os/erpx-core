//! Disposable native Finance development case. Never installs a service or uses
//! an existing application database; fixture cleanup verifies each database lease.
#[allow(dead_code)]
#[path = "../../tests/support/finance/review-composition.rs"]
mod finance;
#[allow(dead_code)]
#[path = "../../tests/support/runtime/private-session-config.rs"]
mod private_fixture;

use erpx_catalog::Manifest;
use erpx_collaboration_server::public::inbox_post_http::{
    CandidateFacts, InboxActor, InboxFieldStatePort, InboxStateInput, InboxStateReceipt,
    InboxVisibilityPort, InboxWriteError, InboxWriteResult, NoticeInput, PgInboxWriteRepository,
    StateChange, change_inbox_state, send_notice_for_actor,
};
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_finance_server::public::sales_invoice_create::{
    SalesInvoiceCreateInput, SalesInvoiceCreateLine,
};
use erpx_identity_access_server::public::{SystemAccountClock, SystemAuthenticationSecrets};
use erpx_platform_composition::collaboration::development_inbox_audience;
use erpx_platform_composition::finance_journal_detail::{
    FinanceJournalDetailService, FinanceJournalReadConfiguration,
};
use erpx_platform_composition::finance_journal_review::FinanceJournalEnvironment;
use erpx_platform_composition::private_development_api::{
    DevelopmentApiConfiguration, assemble_development_api, transit_browser_bundle_router,
};
use erpx_platform_composition::workflow_install::{MandatoryWorkflowAdmission, load_trust};
use erpx_platform_runtime_server::public::postgres::{
    MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, CompanyId, FailureKind, HoldingId,
};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::{
    fs,
    io::{Read, Write},
    net::SocketAddr,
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

#[path = "native-finance-development/tls.rs"]
mod tls;
#[path = "native-finance-development/parse.rs"]
mod parse;
#[path = "native-finance-development/seed.rs"]
mod seed;
#[path = "native-finance-development/serve.rs"]
mod serve;

fn main() {
    parse::main();
}
