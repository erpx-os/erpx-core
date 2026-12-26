//! Composition backend for the native POS day-close command HTTP route.
//!
//! Session, current IAM authority, the serializable Holding unit and the
//! cross-owner day-report facts are resolved here under one transaction. The
//! owner crate supplies the planner, receipt identity and SQL only. No business
//! rule is re-implemented here and no foreign fact is synthesized from a
//! client payload.
use crate::business_http::BusinessScopeSlugs;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use erpx_pos_server::public::commands::PosActor;
use erpx_pos_server::public::day_close::{DayReportFacts, PgPosDayClose};
use erpx_pos_server::public::day_close_http::{
    DayCloseCommand, DayCloseHttpBackend, DayCloseHttpFuture, DayCloseHttpRequest,
    DayCloseHttpResponse, DayCloseHttpTarget, DayCloseReport, DayCloseWitness, execute_day_close,
};
use erpx_pos_server::public::day_receipt::PosDayReceiptIdentity;
use erpx_pos_server::public::day_report::{
    PgPosDayReportSources, PosDayForeignFacts, PosDayOwnedSources, PosDayPmsSaleFact,
    assemble_day_report,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;
/// Transparent alias of the owner crate's future type (kept private there).
type DayFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "POS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_DAY_UNAVAILABLE",
        "The native POS day-close service is unavailable.",
    )
}

fn pool_unbound() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_SCOPED_POOL_REQUIRED",
        "The POS scoped pool is not bound to the configured Company.",
    )
}

fn pool_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_SCOPED_POOL_MISMATCH",
        "The POS scoped pool does not match the authorized unit.",
    )
}

fn select_pool(
    configured_company: &CompanyId,
    authorized_company: &CompanyId,
    pool: Option<&DatabasePool>,
) -> Result<DatabasePool, BusinessError> {
    if configured_company != authorized_company {
        return Err(pool_mismatch());
    }
    pool.cloned().ok_or_else(pool_unbound)
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct DayCloseSources;

impl HoldingWorkSourcePreparation for DayCloseSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct DayCloseConfiguration {
    holding: HoldingId,
    company: CompanyId,
    pool: Option<DatabasePool>,
}

impl DayCloseConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self {
            holding,
            company,
            pool: None,
        }
    }

    pub fn new_scoped(holding: HoldingId, company: CompanyId, pool: DatabasePool) -> Self {
        Self {
            holding,
            company,
            pool: Some(pool),
        }
    }

    fn pool_for(&self, authorized_company: &CompanyId) -> Result<DatabasePool, BusinessError> {
        select_pool(&self.company, authorized_company, self.pool.as_ref())
    }
}

/// Shared source assembly for reads and close commands. Both use the same
/// actual cross-owner witnesses and historical digest representation.
pub(crate) async fn read_current_day_report(
    connection: &mut PgConnection,
    company: &str,
    branch: &str,
    date: &str,
) -> Result<erpx_pos_server::public::day_report::DayReport, Error> {
    let owned = PgPosDayReportSources::new(connection)
        .load(company, branch, date)
        .await?;
    let foreign = foreign_facts(connection, company, branch, date, &owned).await?;
    Ok(assemble_day_report(
        company,
        branch,
        date,
        owned,
        foreign,
        |value| hex::encode(Sha256::digest(value.as_bytes())),
    )?)
}

/// Gather current owner witnesses on the one authorized serializable unit.
async fn foreign_facts(
    connection: &mut PgConnection,
    company: &str,
    branch: &str,
    date: &str,
    owned: &PosDayOwnedSources,
) -> Result<PosDayForeignFacts, Error> {
    let branch_exists = erpx_organization_server::public::pos_issuer::pos_branch_exists(
        connection, company, branch,
    )
    .await?;
    let company_id = CompanyId::new(company).map_err(|_| unavailable())?;
    let commerce_warehouse_ids =
        erpx_commerce_server::public::pos_catalog::read_pos_day_warehouse_ids(
            connection,
            &company_id,
            branch,
        )
        .await?;
    let mut ids = Vec::with_capacity(owned.sales.len());
    for sale in &owned.sales {
        let value: Value =
            serde_json::from_str(&sale.row_json).map_err(|_| unavailable())?;
        ids.push(
            value["id"]
                .as_str()
                .ok_or_else(unavailable)?
                .to_owned(),
        );
    }
    let keys = ids
        .iter()
        .map(|id| format!("pos:{id}:{id}"))
        .collect::<Vec<_>>();
    let bindings=erpx_pms_server::public::native_r3_hospitality_setup_properties::read_pos_day_sale_bindings(connection,company,branch,&keys).await?;
    let mut by_key: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for binding in bindings {
        by_key
            .entry(binding.source_key)
            .or_default()
            .push(binding.record_id);
    }
    let pms_sales = ids
        .into_iter()
        .map(|id| {
            let key = format!("pos:{id}:{id}");
            PosDayPmsSaleFact {
                sale_id: id,
                room_charge_ids: by_key.remove(&key).unwrap_or_default(),
            }
        })
        .collect();
    let accounts = erpx_pos_server::public::read::PgPosWorkspaceRead::new(connection)
        .day_report_accounts(company)
        .await?;
    let finance = erpx_finance_server::public::pos_sources::read_pos_day_finance(
        connection,
        company,
        branch,
        date,
        accounts.get("cogs").map(String::as_str),
        accounts.get("waste").map(String::as_str),
        accounts.get("stripe").map(String::as_str),
    )
    .await?;
    Ok(PosDayForeignFacts {
        company_id: company.into(),
        branch_id: branch.into(),
        business_date: date.into(),
        branch_exists,
        pms_sales,
        commerce_warehouse_ids,
        finance_journals: finance.journal_rows,
        cost_minor: finance.cost_minor,
        waste_minor: finance.waste_minor,
        stripe_clearing_minor: finance.stripe_clearing_minor,
    })
}

fn report_facts(
    report: &erpx_pos_server::public::day_report::DayReport,
) -> Result<DayCloseReport, Error> {
    let blockers = report
        .value
        .get("blockers")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?
        .iter()
        .map(|item| {
            item.get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        })
        .collect();
    let shift_count = report
        .value
        .get("sources")
        .and_then(|value| value.get("shifts"))
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    let company_id = report
        .value
        .get("companyId")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?
        .to_owned();
    let branch_id = report
        .value
        .get("branchId")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?
        .to_owned();
    let business_date = report
        .value
        .get("businessDate")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?
        .to_owned();
    Ok(DayCloseReport {
        facts: DayReportFacts {
            company_id,
            branch_id,
            business_date,
            digest: report.digest.clone(),
            blockers,
            shift_count,
        },
        currency: report
            .value
            .get("currency")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?
            .to_owned(),
        snapshot_json: serde_json::to_string(&report.value)
            .map_err(|_| unavailable())?,
    })
}

/// Day-close witness bound to the current authority and the pre-read report.
struct CurrentDayWitness<'a> {
    current: &'a AuthorizedWorkContext,
    report: DayCloseReport,
    today: String,
}

impl DayCloseWitness for CurrentDayWitness<'_> {
    type Error = PgTransactionError<BusinessError>;

    fn report<'a>(
        &'a self,
        company_id: &'a str,
        branch_id: &'a str,
        business_date: &'a str,
    ) -> DayFuture<'a, DayCloseReport, Error> {
        Box::pin(async move {
            let facts = &self.report.facts;
            if facts.company_id != company_id
                || facts.branch_id != branch_id
                || facts.business_date != business_date
            {
                return Err(unavailable().into());
            }
            Ok(self.report.clone())
        })
    }

    fn same_person<'a>(&'a self, left: &'a str, right: &'a str) -> DayFuture<'a, bool, Error> {
        Box::pin(async move { Ok(left == right || self.current.same_person_user_raw(right)) })
    }

    fn new_id<'a>(&'a self) -> DayFuture<'a, String, Error> {
        Box::pin(async { Ok(uuid::Uuid::new_v4().to_string()) })
    }

    fn today<'a>(&'a self) -> DayFuture<'a, String, Error> {
        Box::pin(async move { Ok(self.today.clone()) })
    }
}

pub struct DayCloseService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: DayCloseConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> DayCloseService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: DayCloseConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        &self.configuration.company
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "pos.reports".into(),
            module: Some("pos".into()),
            destination: "pos".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    pub async fn execute<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: String,
        command: DayCloseCommand,
    ) -> Result<DayCloseHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let configured_pool = self.configuration.pool.clone();
        self.configuration
            .pool_for(&company)
            .map_err(PgTransactionError::Business)?;
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                DayCloseSources,
                move |_connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let configured_pool = configured_pool.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pos.reports")?;
                        let pool = select_pool(
                            &company,
                            &current.selection().workspace().company_id,
                            configured_pool.as_ref(),
                        )?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let actor = PosActor {
                            user_id: current.user_id().clone(),
                            holding_id: current.holding_id().clone(),
                            company_id: workspace.company_id.clone(),
                            branch_id: workspace.branch_id.clone(),
                            department_id: workspace.department_id.clone(),
                            assignment_id: selected.assignment().id.clone(),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                        };
                        let raw_input = match &command {
                            DayCloseCommand::Prepare { branch_id, business_date } => {
                                serde_json::json!({"branchId": branch_id, "businessDate": business_date}).to_string()
                            }
                            DayCloseCommand::Confirm { id, expected_version } => {
                                serde_json::json!({"id": id, "expectedVersion": expected_version}).to_string()
                            }
                        };
                        let identity = PosDayReceiptIdentity::parse(
                            &actor,
                            command.operation(),
                            &key,
                            &raw_input,
                        )?;
                        let now = clock.now();
                        let user_id = current.user_id().clone();
                        let mut witness_current = current;
                        let result = PgUnitOfWork::new(pool)
                            .run_with_context::<_, BusinessError, _, _>(
                                TransactionOptions::default(),
                                &mut witness_current,
                                move |connection, current| {
                                    let company = company.clone();
                                    let actor = actor.clone();
                                    let identity = identity.clone();
                                    let command = command.clone();
                                    let user_id = user_id.clone();
                                    Box::pin(async move {
                        let branch_and_date = match &command {
                            DayCloseCommand::Prepare { branch_id, business_date } => {
                                (branch_id.clone(), business_date.clone())
                            }
                            DayCloseCommand::Confirm { id, .. } => {
                                let row = sqlx::query(
                                    "SELECT branch_id,business_date FROM pos_day_closes WHERE company_id=$1 AND id=$2",
                                )
                                .bind(company.as_str())
                                .bind(id)
                                .fetch_optional(&mut *connection)
                                .await?
                                .ok_or_else(|| BusinessError::new(
                                    FailureKind::NotFound,
                                    "POS_NOT_FOUND",
                                    "Day close not found.",
                                ))?;
                                (row.try_get("branch_id")?, row.try_get("business_date")?)
                            }
                        };
                        let (branch_id, business_date) = branch_and_date;
                        {
                            let mut lock = PgPosDayClose::new(connection);
                            lock.lock_company(company.as_str()).await?;
                        }
                        let report=read_current_day_report(connection,company.as_str(),&branch_id,&business_date).await?;
                        let report = report_facts(&report)?;
                        let witness = CurrentDayWitness {
                            current: *current,
                            report,
                            today: erpx_pos_server::public::read::PosWorkspaceRepository::business_date(&mut erpx_pos_server::public::read::PgPosWorkspaceRead::new(connection),&company,now).await?,
                        };
                        let mut store = PgPosDayClose::new(connection);
                        let (id, receipt) =
                            execute_day_close(&actor, &identity, &command, &mut store, &witness, now)
                                .await?;
                        Ok(DayCloseHttpResponse {
                            data: day_close_acknowledgement(&id, &receipt, &command)?,
                            context: serde_json::json!({
                                "userId": user_id.as_str(),
                                "companyId": company.as_str(),
                            }),
                        })
                                    })
                                }
                            )
                            .await?;
                        Ok(result)
                    })
                },
            )
            .await
    }
}

pub struct DayCloseBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<DayCloseService<C>>,
}

impl<C: Clock + Send + Sync + 'static> DayCloseBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<DayCloseService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> DayCloseHttpBackend for DayCloseBackend<C> {
    fn execute<'a>(
        &'a self,
        request: DayCloseHttpRequest<'a>,
    ) -> DayCloseHttpFuture<'a, DayCloseHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .execute(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.key.as_str().to_owned(),
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

/// Build the owner router bound to a backend; the lead mounts the result.
pub fn pos_day_close_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    backend: Arc<dyn DayCloseHttpBackend>,
) -> Result<Router, BusinessError> {
    erpx_pos_server::public::day_close_http::pos_day_close_router(vec![DayCloseHttpTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend,
    }])
}

fn day_close_acknowledgement(
    id: &str,
    receipt: &str,
    command: &DayCloseCommand,
) -> Result<serde_json::Value, BusinessError> {
    let invalid = || {
        BusinessError::new(
            FailureKind::Unavailable,
            "POS_DAY_SOURCE_INVALID",
            "The POS day-close acknowledgement could not be read back.",
        )
    };
    let state = match command {
        DayCloseCommand::Prepare { .. } => "prepared",
        DayCloseCommand::Confirm { id: expected, .. } if expected == id => "confirmed",
        _ => return Err(invalid()),
    };
    let value: serde_json::Value = serde_json::from_str(receipt).map_err(|_| invalid())?;
    if id.trim().is_empty()
        || id.len() > 200
        || value != serde_json::json!({"id": id, "state": state})
    {
        return Err(invalid());
    }
    Ok(value)
}

#[test]
fn day_close_receipt_matches_command_and_record() {
    let command = DayCloseCommand::Confirm {
        id: "close1".into(),
        expected_version: 1,
    };
    let receipt = r#"{"id":"close1","state":"confirmed"}"#;
    assert!(day_close_acknowledgement("close1", receipt, &command).is_ok());
    assert!(day_close_acknowledgement("other", receipt, &command).is_err());
    for invalid in [
        "bad",
        r#"{"id":"close1","state":"prepared"}"#,
        r#"{"id":"other","state":"confirmed"}"#,
        r#"{"id":"close1","state":"confirmed","extra":true}"#,
    ] {
        assert!(day_close_acknowledgement("close1", invalid, &command).is_err());
    }
}

#[tokio::test]
async fn day_close_scoped_pool_selection_requires_bound_matching_company() {
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    let holding = HoldingId::new("h001").unwrap();
    let company = CompanyId::new("company").unwrap();
    let other = CompanyId::new("other").unwrap();
    let pool = connect_pool_lazy(
        &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
            .unwrap(),
        PoolLimits::default(),
    )
    .unwrap();
    let unbound = DayCloseConfiguration::new(holding.clone(), company.clone());
    assert_eq!(
        unbound.pool_for(&company).err().unwrap().code,
        "POS_SCOPED_POOL_REQUIRED"
    );
    assert_eq!(
        select_pool(&company, &other, Some(&pool))
            .err()
            .unwrap()
            .code,
        "POS_SCOPED_POOL_MISMATCH"
    );
    assert_eq!(
        select_pool(&company, &other, None).err().unwrap().code,
        "POS_SCOPED_POOL_MISMATCH"
    );
    assert!(select_pool(&company, &company, Some(&pool)).is_ok());
    let bound = DayCloseConfiguration::new_scoped(holding, company.clone(), pool);
    assert!(bound.pool_for(&company).is_ok());
    assert_eq!(
        bound.pool_for(&other).err().unwrap().code,
        "POS_SCOPED_POOL_MISMATCH"
    );
}
