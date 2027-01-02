//! Actual Account/SSO, sealed IAM and Commercial fixture for the service seam.
//! Synthetic chart/source data lives only in exact leased databases. Journal
//! provenance is produced by the real Workflow ledger and Finance store.
#[path = "../rust-account-revocation.rs"]
pub mod account;
use account::System;
#[cfg(feature = "existing-business")]
use erpx_catalog::{
    Ed25519Trust, Manifest, Migration, ProductId, Surface, TrustSnapshot, TrustedEntry, Version,
    WorkflowRef, sign,
};
use erpx_commercial_server::public::purchases::*;
use erpx_finance_server::public::{journal_review::*, *};
use erpx_identity_access_server::public::{
    AuthenticationSecrets, DeviceProof, PresentedSecrets, SecretPurpose,
    SystemAuthenticationSecrets,
    command_metadata::project_command_iam,
    effective_authority::{AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest},
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_composition::finance_journal_review::*;
#[cfg(feature = "existing-business")]
use erpx_platform_composition::workflow_install::{
    MandatoryWorkflowAdmission, SignedManifestTrust, install_signed_product_default_workflow,
    load_trust,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    IdentifierSource, RecordId,
};
use erpx_workflow_server::public::commands::*;
use sqlx::PgConnection;
use std::sync::Arc;
pub type Error = PgTransactionError<BusinessError>;
pub type TestClock = account::fixture::MutableClock;
pub struct Prepared {
    pub pool: DatabasePool,
    pub system: System,
    pub maker: DeviceProof,
    pub maker_token: erpx_identity_access_server::public::OpaqueSecret,
    pub reviewer: DeviceProof,
    pub reviewer_token: erpx_identity_access_server::public::OpaqueSecret,
    pub reviewer_central: PresentedSecrets,
    pub reviewer_selection: HoldingWorkspaceRequest,
    pub maker_selection: HoldingWorkspaceRequest,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub configuration: FinanceJournalConfiguration,
}
#[cfg(feature = "existing-business")]
pub const FINANCE_WORKFLOW_MANIFEST_ENV: &str = "ERPX_FINANCE_WORKFLOW_MANIFEST";
#[cfg(feature = "existing-business")]
fn ephemeral_workflow(company: &CompanyId) -> (SignedManifestTrust, Manifest, TrustSnapshot) {
    use erpx_catalog::{RingSeal, SealPort as _};
    let key = RingSeal.generate().unwrap();
    let mut manifest = Manifest {
        schema: 1,
        product_id: ProductId::new("finance").unwrap(),
        owner: "finance-team".into(),
        publisher: "ERPX".into(),
        version: Version::new(1, 0, 0),
        digest: "a".repeat(64),
        signature: None,
        provides_api_major: 3,
        requires_api_major_min: 2,
        surfaces: vec![Surface::Standalone],
        permissions: Vec::new(),
        routes: vec!["/finance".into()],
        entrypoint: "/finance".into(),
        depends_on: Vec::new(),
        companies: vec![company.as_str().to_owned()],
        migration: Migration {
            id: "m1".into(),
            reversible: true,
        },
        default_workflow: Some(WorkflowRef::new("approve", 3).unwrap()),
    };
    manifest.signature = Some(sign(key.pkcs8(), &manifest).unwrap());
    let entry = TrustedEntry::new(
        manifest.publisher.clone(),
        manifest.owner.clone(),
        manifest.product_id.clone(),
        &hex::encode(key.public_key()),
    )
    .unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let snapshot = TrustSnapshot::new(vec![entry], now, 86_400);
    let trust =
        SignedManifestTrust::new(Ed25519Trust::from_snapshot(snapshot.clone(), now).unwrap());
    (trust, manifest, snapshot)
}
#[cfg(feature = "existing-business")]
pub fn local_workflow_anchor(company: &CompanyId) -> (serde_json::Value, serde_json::Value) {
    let (_, manifest, snapshot) = ephemeral_workflow(company);
    let trust = serde_json::json!({
        "issued_at_unix": snapshot.issued_at_unix,
        "max_age_secs": snapshot.max_age_secs,
        "entries": snapshot.entries.iter().map(|entry| serde_json::json!({
            "publisher": entry.publisher,
            "owner": entry.owner,
            "product_id": entry.product_id.as_str(),
            "public_key_hex": hex::encode(entry.public_key),
        })).collect::<Vec<_>>(),
    });
    (serde_json::to_value(&manifest).unwrap(), trust)
}
#[cfg(feature = "existing-business")]
fn signed_workflow(company: &CompanyId) -> (SignedManifestTrust, Manifest) {
    let trust_path =
        std::env::var(erpx_platform_composition::catalog_verify::TRUST_ENV).unwrap_or_default();
    let manifest_path = std::env::var(FINANCE_WORKFLOW_MANIFEST_ENV).unwrap_or_default();
    if trust_path.is_empty() != manifest_path.is_empty() {
        panic!(
            "ARCH-05 canonical signer absent: ERPX_CATALOG_TRUST_CONFIG and ERPX_FINANCE_WORKFLOW_MANIFEST must be set together or both unset; partial trust configuration refused"
        );
    }
    if !trust_path.is_empty() {
        let trust = load_trust(std::path::Path::new(&trust_path)).unwrap_or_else(|error| {
            panic!(
                "ARCH-05 canonical signer absent: ERPX_CATALOG_TRUST_CONFIG snapshot rejected: {}",
                error.code
            )
        });
        let raw = std::fs::read_to_string(&manifest_path).unwrap_or_else(|_| {
            panic!(
                "ARCH-05 canonical signer absent: signed finance manifest unreadable at ERPX_FINANCE_WORKFLOW_MANIFEST"
            )
        });
        let manifest = Manifest::from_json(&raw).unwrap_or_else(|_| {
            panic!(
                "ARCH-05 canonical signer absent: signed finance manifest invalid at ERPX_FINANCE_WORKFLOW_MANIFEST"
            )
        });
        return (trust, manifest);
    }
    let (trust, manifest, _) = ephemeral_workflow(company);
    (trust, manifest)
}
#[cfg(feature = "existing-business")]
pub fn fixture_admission(company: &CompanyId) -> MandatoryWorkflowAdmission {
    let (trust, manifest) = signed_workflow(company);
    MandatoryWorkflowAdmission::from_verified_manifest(&trust, &manifest, company).unwrap_or_else(
        |error| {
            panic!(
                "ARCH-05 signed finance workflow admission rejected for company {}: {}",
                company.as_str(),
                error.code
            )
        },
    )
}
impl Prepared {
    #[cfg(feature = "existing-business")]
    pub fn admission(&self) -> MandatoryWorkflowAdmission {
        fixture_admission(&CompanyId::new("company").unwrap())
    }
    pub fn administration(&self) -> FinanceJournalReviewAdministration<TestClock> {
        let administration = FinanceJournalReviewAdministration::new(
            self.authorizer.clone(),
            self.configuration.clone(),
            self.system.scenario.clock.clone(),
        );
        #[cfg(feature = "existing-business")]
        let administration = administration.with_admission(Some(self.admission()));
        administration
    }
    pub fn administration_without_admission(
        &self,
    ) -> FinanceJournalReviewAdministration<TestClock> {
        FinanceJournalReviewAdministration::new(
            self.authorizer.clone(),
            self.configuration.clone(),
            self.system.scenario.clock.clone(),
        )
    }
    pub async fn create(&self, key: &str, opening: bool) -> Result<(), Error> {
        let key = key.to_owned();
        let clock = self.system.scenario.clock.clone();
        let config = self.configuration.clone();
        self.authorizer.execute_with_sources("acme.example.test",self.maker.clone(),self.maker_selection.clone(),WorkAuthorizationRequest{permission:"finance.write".into(),module:Some("finance".into()),destination:"finance/journals".into(),api:true},config,move|c,current|{
   let key=key.clone();let clock=clock.clone();Box::pin(async move{
    let actor=finance_actor(current);let draft=draft(opening);let input=CommandJson::from_serializable(&serde_json::json!({"chartId":"chart","periodId":"period","entryDate":"2026-01-01","currency":"THB","isOpening":opening,"sourceType":draft.source_type,"sourceId":draft.source_id,"lines":draft.lines}))?;
    let request=WorkflowRequest{key:key.clone(),operation:"finance.journal.create".into(),record_id:format!("journal-{key}"),input};
    let mut authority=CreationAuthority{current,clock:clock.as_ref()};let mut effects=CreationEffects{current,actor,draft,clock:clock.as_ref(),plan:None};let mut ids=Ids;
    let outcome=PgCommandLedger::new(current.selection().workspace().company_id.clone(),c,&mut authority,clock.as_ref(),&mut ids).execute(&request,&mut effects).await?;
    assert!(!outcome.replayed);Ok(())
   })
  }).await
    }
    pub async fn review(
        &self,
        id: &str,
        key: &str,
        input: JournalReviewInput,
    ) -> Result<JournalReviewResult, Error> {
        self.administration()
            .review(
                "acme.example.test",
                self.reviewer.clone(),
                self.reviewer_selection.clone(),
                command(id, key, input),
            )
            .await
    }
}
pub fn command(id: &str, key: &str, input: JournalReviewInput) -> JournalReviewCommand {
    JournalReviewCommand {
        key: CommandKey::new(key).unwrap(),
        journal_id: RecordId::new(id).unwrap(),
        input,
    }
}
pub fn post() -> JournalReviewInput {
    JournalReviewInput::Post {
        expected_version: 1,
    }
}
pub fn reverse() -> JournalReviewInput {
    JournalReviewInput::Reverse {
        period_id: "period".into(),
        entry_date: "2026-01-10".into(),
        memo: None,
    }
}
pub fn business<T>(result: Result<T, Error>, code: &str) {
    match result {
        Err(PgTransactionError::Business(e)) => assert_eq!(e.code, code),
        Err(PgTransactionError::Persistence(e)) => {
            panic!("expected current business denial {code}, got persistence {e:?}")
        }
        Ok(_) => panic!("expected current business denial {code}, got success"),
    }
}
pub async fn setup(system: System) -> Prepared {
    setup_with_finance(system, true).await
}
pub async fn setup_with_finance(system: System, finance: bool) -> Prepared {
    setup_with_references(system, finance, true, 3_600_000).await
}
/// Service's first customer has no Finance purchase, ledger or FX prerequisite.
pub async fn setup_service_customer_without_finance_references(system: System) -> Prepared {
    setup_with_references(system, false, false, 3_600_000).await
}
pub async fn setup_without_finance_references(system: System) -> Prepared {
    setup_with_references(system, true, false, 3_600_000).await
}
pub async fn setup_without_finance_references_with_lifetime(
    system: System,
    lifetime_ms: i64,
) -> Prepared {
    assert!(lifetime_ms > 0 && lifetime_ms <= 24 * 60 * 60 * 1000);
    setup_with_references(system, true, false, lifetime_ms).await
}
pub fn finance_pool(system: &System) -> DatabasePool {
    system.holdings[0].clone()
}
pub fn people_pool(system: &System, scoped: Option<DatabasePool>) -> DatabasePool {
    scoped.unwrap_or_else(|| system.holdings[0].clone())
}
pub fn people_assignment(user: &str) -> String {
    format!("people-{user}")
}
pub async fn setup_people(system: System) -> Prepared {
    setup_people_with_lifetime(system, 3_600_000).await
}
pub async fn setup_people_with_lifetime(system: System, lifetime_ms: i64) -> Prepared {
    setup_people_on_with_lifetime(system, None, lifetime_ms).await
}
pub async fn setup_people_on(system: System, scoped: DatabasePool) -> Prepared {
    setup_people_on_with_lifetime(system, Some(scoped), 3_600_000).await
}
pub async fn setup_people_on_with_lifetime(
    system: System,
    scoped: Option<DatabasePool>,
    lifetime_ms: i64,
) -> Prepared {
    assert!(lifetime_ms > 0 && lifetime_ms <= 24 * 60 * 60 * 1000);
    let pool = people_pool(&system, scoped);
    setup_core(
        system,
        false,
        false,
        lifetime_ms,
        pool,
        "people",
        "custom_people_review",
        "[\"people_payroll\"]",
        "[\"payroll.read\",\"payroll.prepare\",\"payroll.approve\",\"module.people_payroll.read\"]",
        "[\"holding\",\"branch\"]",
        true,
    )
    .await
}
pub async fn assert_people_isolated_from(p: &Prepared, finance: &DatabasePool) {
    assert_people_isolated(p).await;
    let leaked: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM assignments WHERE id IN ('people-fixture-a','people-fixture-b')",
    )
    .fetch_one(finance.raw())
    .await
    .unwrap();
    assert_eq!(
        leaked, 0,
        "people assignments must not land on the finance pool"
    );
}
pub async fn assert_people_isolated(p: &Prepared) {
    let grants: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM company_package_grants WHERE company_id='company' AND package_id='finance'",
    )
    .fetch_one(p.pool.raw())
    .await
    .unwrap();
    assert_eq!(grants, 0, "people fixture must not grant finance");
    let refs: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM finance_charts WHERE company_id='company'",
    )
    .fetch_one(p.pool.raw())
    .await
    .unwrap();
    assert_eq!(refs, 0, "people fixture must not seed finance references");
    let seeded: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM assignments WHERE id IN ('people-fixture-a','people-fixture-b')",
    )
    .fetch_one(p.pool.raw())
    .await
    .unwrap();
    assert_eq!(seeded, 2, "people assignments must land on the people pool");
}
async fn setup_with_references(
    system: System,
    finance: bool,
    references: bool,
    lifetime_ms: i64,
) -> Prepared {
    let pool = finance_pool(&system);
    setup_core(
        system,
        finance,
        references,
        lifetime_ms,
        pool,
        "finance",
        "custom_finance_review",
        "[\"finance\"]",
        "[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\"]",
        "[\"holding\",\"branch\",\"department\"]",
        false,
    )
    .await
}
#[allow(clippy::too_many_arguments)]
async fn setup_core(
    system: System,
    finance: bool,
    references: bool,
    lifetime_ms: i64,
    pool: DatabasePool,
    prefix: &str,
    role: &str,
    modules: &str,
    permissions: &str,
    scopes: &str,
    isolated: bool,
) -> Prepared {
    let maker_central = account::login(&system, "a@example.test", None).await;
    let maker = account::child(&system, &maker_central, account::ACME).await;
    let reviewer_central = account::login(&system, "b@example.test", None).await;
    let reviewer = account::child(&system, &reviewer_central, account::ACME).await;
    let now = system.scenario.clock.now().get();
    let expires = now
        .checked_add(lifetime_ms)
        .expect("synthetic authority expiry overflow");
    if isolated {
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)VALUES('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active') ON CONFLICT DO NOTHING;INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','{role}','Current people reviewer',false,1,'active') ON CONFLICT DO NOTHING;INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','{role}',1,'{permissions}','[]','{scopes}','synthetic-fixture',0) ON CONFLICT DO NOTHING"))).execute(pool.raw()).await.unwrap();
    } else {
        sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)VALUES('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active');INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','custom_finance_review','Current finance reviewer',false,1,'active');INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_finance_review',1,'[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0)").execute(pool.raw()).await.unwrap();
    }
    let conflict = if isolated {
        " ON CONFLICT DO NOTHING"
    } else {
        ""
    };
    for (user, session) in [
        ("fixture-a", &maker.result.session_id),
        ("fixture-b", &reviewer.result.session_id),
    ] {
        let assignment = format!("{prefix}-{user}");
        if isolated {
            sqlx::query(sqlx::AssertSqlSafe(format!("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)VALUES($1,$2,$5,$6,'company',$3,$4,3,'holding'){conflict}"))).bind(&assignment).bind(user).bind(now-1000).bind(expires).bind(role).bind(modules).execute(pool.raw()).await.unwrap();
        } else {
            sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)VALUES($1,$2,'custom_finance_review','[\"finance\"]','company',$3,$4,3,'holding')").bind(&assignment).bind(user).bind(now-1000).bind(expires).execute(pool.raw()).await.unwrap();
        }
        sqlx::query(sqlx::AssertSqlSafe(format!("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at)VALUES($1,$2,'company',$3,3,7,$4,$5){conflict}"))).bind(session).bind(user).bind(&assignment).bind(expires).bind(now).execute(pool.raw()).await.unwrap();
    }
    if references {
        sqlx::raw_sql("INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at)VALUES('chart','company','Primary','THB','fixture-a',0,0),('book-chart','company','Secondary','THB','fixture-a',0,0);INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at)VALUES('period','company','January','2026-01-01','2026-01-31',0);INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at)VALUES('cash','company','chart','100','Cash','asset',0,0),('sales','company','chart','400','Sales','revenue',0,0),('book-cash','company','book-chart','100','Cash','asset',0,0),('book-sales','company','book-chart','400','Sales','revenue',0,0);INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at)VALUES('rate','company','THB','2026-01-01',2,'fixture-a',1)").execute(pool.raw()).await.unwrap();
    }
    if finance {
        grant_until(&pool, now, expires).await;
    }
    #[cfg(feature = "existing-business")]
    if prefix == "finance" {
        let company = CompanyId::new("company").unwrap();
        let (trust, manifest) = signed_workflow(&company);
        let pool = pool.clone();
        let installed = tokio::task::spawn_blocking(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async move {
                use sqlx::Connection as _;
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut transaction = connection.begin().await.unwrap();
                match install_signed_product_default_workflow(
                    &mut transaction,
                    &trust,
                    &manifest,
                    &company,
                )
                .await
                {
                    Ok(_) => {
                        transaction.commit().await.unwrap();
                        Ok(())
                    }
                    Err(error) => {
                        let _ = transaction.rollback().await;
                        Err(error)
                    }
                }
            })
        })
        .await
        .expect("verified default workflow install task failed");
        installed.unwrap_or_else(|error| {
            panic!(
                "ARCH-05 verified default workflow install rejected: {}",
                match &error {
                    PgTransactionError::Business(error) => error.code,
                    PgTransactionError::Persistence(_) => "WORKFLOW_INSTALL_PERSISTENCE",
                }
            )
        });
    }
    let authorizer = Arc::new(
        HoldingWorkAuthorizer::new(
            system.control.clone(),
            pool.clone(),
            HoldingId::new("h001").unwrap(),
            account::fixture::account::policy(),
            system.scenario.clock.clone(),
            account::fixture::account::holding_registry(),
        )
        .unwrap(),
    );
    let configuration = FinanceJournalConfiguration::new(
        FinanceJournalEnvironment::Development,
        HoldingId::new("h001").unwrap(),
        CompanyId::new("company").unwrap(),
        Arc::new(current_package_catalogue().unwrap()),
    )
    .unwrap();
    Prepared {
        pool: pool.clone(),
        maker: proof(&maker.token),
        maker_token: maker.token.clone(),
        reviewer: proof(&reviewer.token),
        reviewer_token: reviewer.token,
        maker_selection: selection_for(prefix, "fixture-a"),
        reviewer_selection: selection_for(prefix, "fixture-b"),
        reviewer_central,
        system,
        authorizer,
        configuration,
    }
}
pub async fn grant(pool: &DatabasePool, now: i64) {
    grant_until(
        pool,
        now,
        now.checked_add(3_600_000)
            .expect("synthetic grant expiry overflow"),
    )
    .await;
}
async fn grant_until(pool: &DatabasePool, now: i64, expires: i64) {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)VALUES('company','finance',1,'active',0,$2,1,'Synthetic reviewed finance purchase','public synthetic evidence',$1)").bind(now-1000).bind(expires).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)SELECT 'finance-origin-grant','company','finance','fixture-a','synthetic-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 FROM company_package_grants WHERE company_id='company'AND package_id='finance'").bind(now).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}
fn proof(raw: &erpx_identity_access_server::public::OpaqueSecret) -> DeviceProof {
    DeviceProof {
        active: Some(SystemAuthenticationSecrets.digest(SecretPurpose::Session, raw)),
        ..Default::default()
    }
}
fn selection_for(prefix: &str, user: &str) -> HoldingWorkspaceRequest {
    HoldingWorkspaceRequest {
        company_id: CompanyId::new("company").unwrap(),
        branch_slug: None,
        department_slug: None,
        expected: Some(ExpectedWorkSelection {
            revision: 7,
            assignment_id: AssignmentId::new(format!("{prefix}-{user}")).unwrap(),
            assignment_version: 3,
        }),
        mutation: true,
    }
}
fn draft(opening: bool) -> JournalDraft {
    JournalDraft{chart_id:"chart".into(),period_id:"period".into(),entry_date:"2026-01-01".into(),currency:"THB".into(),fx_rate:None,is_opening:opening,memo:"Actual native journal origin".into(),source_type:if opening{"opening_import"}else{"manual"}.into(),source_id:opening.then(||"chart".into()),lines:serde_json::from_value(serde_json::json!([{"accountId":"cash","debit":"100.00","credit":"0"},{"accountId":"sales","debit":"0","credit":"100.00"}])).unwrap()}
}
fn finance_actor(current: &AuthorizedWorkContext) -> FinanceActor {
    FinanceActor {
        holding_id: current.holding_id().clone(),
        company_id: current.selection().workspace().company_id.clone(),
        user_id: current.user_id().clone(),
        assignment_id: current.selection().assignment().id.clone(),
    }
}
fn current_actor(current: &AuthorizedWorkContext) -> Result<CommandActor, BusinessError> {
    let a = current.selection().assignment();
    let w = current.selection().workspace();
    Ok(CommandActor {
        user_id: current.user_id().clone(),
        assignment_id: a.id.clone(),
        role: a.role.clone(),
        company_id: w.company_id.clone(),
        branch_id: w
            .branch_id
            .as_ref()
            .map(|x| CommandField::Value(x.as_str().into()))
            .unwrap_or(CommandField::Null),
        department_id: w
            .department_id
            .as_ref()
            .map(|x| CommandField::Value(x.as_str().into()))
            .unwrap_or(CommandField::Null),
        authority: CommandField::Value(WorkAuthority {
            session_id: current.session_id().as_str().into(),
            revision: current.selection().revision(),
            assignment_version: a.version,
        }),
        iam: CommandField::Value(CommandJson::from_serializable(&project_command_iam(
            current,
        )?)?),
        assignment_scope_kind: match a.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        assignment_scope_node_id: a.scope_node_id.as_ref().map(|s| s.as_str().into()),
    })
}
struct Ids;
impl IdentifierSource for Ids {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).unwrap()
    }
}
fn convert(e: PgTransactionError<JournalError>) -> Error {
    match e {
        PgTransactionError::Persistence(e) => PgTransactionError::Persistence(e),
        PgTransactionError::Business(e) => {
            BusinessError::new(e.kind, e.code, "Actual native Finance preparation failed.").into()
        }
    }
}
struct CreationAuthority<'a> {
    current: &'a AuthorizedWorkContext,
    clock: &'a TestClock,
}
impl PgCommandAuthority for CreationAuthority<'_> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_commercial_authority_sources(c).await?;
        lock_journal_review_sources(c).await
    }
    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        self.current.require_permission("finance.write")?;
        if self.clock.now().get() >= self.current.expires_at() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "EXPIRED",
                "Actual source authority expired.",
            )
            .into());
        }
        Ok(current_actor(self.current)?)
    }
    async fn verify_command(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
        disposition: CommandDisposition,
    ) -> Result<(), Error> {
        PgCompanyPurchaseReader::new(
            self.current.holding_id().clone(),
            self.current.selection().workspace().company_id.clone(),
            c,
            &current_package_catalogue()?,
        )
        .inspect(
            &PurchaseRequest {
                capabilities: vec!["finance.accounting".into()],
                purpose: if disposition == CommandDisposition::Replay {
                    CapabilityPurpose::History
                } else {
                    CapabilityPurpose::NewWork
                },
                mode: PackageEnforcementMode::Enforced,
            },
            self.clock.now(),
        )
        .await?
        .require_allowed()?;
        Ok(())
    }
}
struct PreparationAuthority<'a>(&'a AuthorizedWorkContext);
impl JournalAuthority for PreparationAuthority<'_> {
    type Error = PgTransactionError<JournalError>;
    async fn authorize(
        &mut self,
        actor: &FinanceActor,
        _: &JournalDraft,
    ) -> Result<(), Self::Error> {
        if actor != &finance_actor(self.0) || !self.0.has_permission("finance.write") {
            return Err(JournalError {
                kind: FailureKind::Forbidden,
                code: "PREPARATION_CURRENT_AUTHORITY_REQUIRED",
                message: "Actual current Finance permission required.".into(),
            }
            .into());
        }
        Ok(())
    }
}
struct CreationEffects<'a> {
    current: &'a AuthorizedWorkContext,
    actor: FinanceActor,
    draft: JournalDraft,
    clock: &'a TestClock,
    plan: Option<JournalPreparation>,
}
impl PgOwnerCommandEffects for CreationEffects<'_> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_journal_review_sources(c).await
    }
    async fn prepare(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        r: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let rules = embedded_currency_rules().unwrap();
        let collation = FinanceCollation::english().unwrap();
        let mut authority = PreparationAuthority(self.current);
        let mut ports = PgJournalPreparation::new(
            c,
            &self.actor,
            &mut authority,
            self.clock,
            &rules,
            &collation,
        )
        .map_err(convert)?;
        let plan = prepare_journal(
            &mut ports,
            &self.actor,
            &self.draft,
            &CommandKey::new(&r.key)?,
            JournalStatus::Draft,
        )
        .await
        .map_err(convert)?;
        let output = WorkflowOutput {
            version: 1,
            result: CommandJson::from_serializable(plan.result())?,
            event_scope: None,
        };
        self.plan = Some(plan);
        Ok(output)
    }
    async fn apply(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        PgJournalStore::new(
            self.actor.holding_id.clone(),
            self.actor.company_id.clone(),
            c,
        )
        .persist(self.plan.as_ref().unwrap())
        .await
        .map_err(convert)
    }
    async fn retain(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        r: &WorkflowRequest,
    ) -> Result<(), Error> {
        let row: (String, String, i64) = sqlx::query_as(
            "SELECT status,created_by,version::bigint FROM finance_journals WHERE id=$1",
        )
        .bind(&r.record_id)
        .fetch_one(c)
        .await?;
        assert_eq!(
            row,
            ("draft".into(), self.current.user_id().as_str().into(), 1)
        );
        Ok(())
    }
}
