//! Re-runnable Ezze development seed. Uses real native owner ports and normal
//! Account sign-in/SSO. Never installs a service, creates a database, invents an
//! authorized actor, or updates business tables from this executable.
//! Run with `cargo run -p erpx-platform-composition --features private-development-api
//! --example native-ezze-h004-development -- --plan`, or supply `--verify` /
//! `--apply`, private native config, owner credentials, absolute private state
//! path, and (for apply) optional independent reviewer credentials. A submitted
//! generic DemoOpeningStock count waits for real review; it never certifies the
//! separate POS-specific initial-stock procedure. Existing Company/owner grants
//! must already be provisioned through normal onboarding.
use erpx_identity_access_server::public::{
    AccountAuthentication, AccountPolicy, Argon2Passwords, AuthenticationSecrets, DeviceProof,
    HoldingOrigin, PostgresAccountRepository, PresentedSecrets, SecretPurpose, SystemAccountClock,
    SystemAuthenticationSecrets,
    account_holding_bindings::{ConfiguredAccountHolding, ConfiguredHoldingRegistry},
    account_revocation::{AccountHoldingWriter, PostgresAccountWorkContextInvalidation},
    account_sso::{AccountSso, PostgresAccountSso, SsoPolicy, SystemSsoCryptography},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkContextInspector, HoldingWorkspaceRequest},
};
use erpx_platform_composition::{
    native_work_roles::{self, WorkRoleAction},
    pos::{PosConfiguration, PosService},
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PgTransactionError, PgWorkFuture, PoolLimits, connect_pool,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    TimestampMillis,
};
use erpx_pos_server::public::commands::{PosCommand, PosOperation};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Arc,
};

const COMPANY: &str = "ezze-co";
const BRANCH: &str = "ezze-main";
const WAREHOUSE: &str = "ezze-main-wh";
const HOST: &str = "ezze-dev.jesadakorn.com";
const PROVENANCE: &str = "Demo recipe quantities and costs — pending restaurant confirmation; editable in POS catalogue settings. Published menu prices are separate source evidence.";
type Error = PgTransactionError<BusinessError>;
fn invalid(code: &'static str) -> BusinessError {
    BusinessError::invalid(
        code,
        "Review the explicit Ezze development seed configuration.",
    )
}
fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(e) => e,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "EZZE_SEED_PERSISTENCE",
            "Native seed persistence failed; no database credentials are included in this error.",
        ),
    }
}
fn private_json(path: &Path) -> Result<Value, BusinessError> {
    let meta = fs::symlink_metadata(path).map_err(|_| invalid("EZZE_PRIVATE_FILE_REQUIRED"))?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.permissions().mode() & 0o077 != 0 {
        return Err(invalid("EZZE_PRIVATE_FILE_REQUIRED"));
    }
    serde_json::from_slice(&fs::read(path).map_err(|_| invalid("EZZE_PRIVATE_FILE_REQUIRED"))?)
        .map_err(|_| invalid("EZZE_PRIVATE_JSON_INVALID"))
}
fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str, BusinessError> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid("EZZE_SEED_INPUT_INVALID"))
}
fn database(v: &Value, name: &str) -> Result<DatabaseConfig, BusinessError> {
    let raw = text(v, "url")?;
    let url = url::Url::parse(raw).map_err(|_| invalid("EZZE_DEVELOPMENT_DATABASE_REQUIRED"))?;
    if url.host_str() != Some("127.0.0.1")
        || url.port_or_known_default().unwrap_or(5432) != 5432
        || url.path() != format!("/{name}")
    {
        return Err(invalid("EZZE_DEVELOPMENT_DATABASE_REQUIRED"));
    }
    DatabaseConfig::from_url(raw).map_err(|_| invalid("EZZE_DEVELOPMENT_DATABASE_REQUIRED"))
}
fn key(name: &str) -> String {
    let mut b = Sha256::digest(format!("erpx-ezze-native-seed-v1:{name}").as_bytes()).to_vec();
    b[6] = (b[6] & 15) | 64;
    b[8] = (b[8] & 63) | 128;
    let h = hex::encode(&b[..16]);
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}
fn read_fixture() -> Result<Value, BusinessError> {
    let v: Value = serde_json::from_str(include_str!("../../fixtures/pos/ezze-catalogue.json"))
        .map_err(|_| invalid("EZZE_FIXTURE_INVALID"))?;
    if v["currency"] != "USD"
        || v["timezone"] != "America/Los_Angeles"
        || v["items"].as_array().map(Vec::len) != Some(369)
    {
        return Err(invalid("EZZE_FIXTURE_INVALID"));
    }
    Ok(v)
}

#[derive(Clone)]
struct SeedSources;
impl HoldingWorkSourcePreparation for SeedSources {
    fn prepare<'a>(&'a self, c: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::finance_setup::lock_finance_setup_sources(c).await?;
            erpx_organization_server::public::lock_hierarchy_sources(c).await?;
            erpx_commerce_server::public::pos_catalog::lock_pos_catalog(c).await?;
            Ok(())
        })
    }
}
struct SeedSession {
    authorizer: Arc<HoldingWorkAuthorizer>,
    pos: PosService<SystemAccountClock>,
    proof: DeviceProof,
    selection: HoldingWorkspaceRequest,
    user_id: String,
    clock: Arc<SystemAccountClock>,
}
impl SeedSession {
    async fn login(config: &Value, credentials: &Value) -> Result<Self, BusinessError> {
        if config["mode"] != "development"
            || config["accountHost"] != "account-dev-erpx.jesadakorn.com"
            || config["requireEmailVerification"] != true
        {
            return Err(invalid("EZZE_DEVELOPMENT_CONFIG_REQUIRED"));
        }
        let holdings = config["holdings"]
            .as_array()
            .ok_or_else(|| invalid("EZZE_DEVELOPMENT_CONFIG_REQUIRED"))?;
        let h = holdings
            .iter()
            .find(|h| h["holdingId"] == "h004")
            .ok_or_else(|| invalid("EZZE_H004_REQUIRED"))?;
        if h["host"] != HOST || h["slug"] != "ezze" {
            return Err(invalid("EZZE_H004_REQUIRED"));
        }
        let control_config = database(&config["control"], "erpx_dev_control")?;
        let holding_config = database(&h["database"], "erpx_dev_h004_write")?;
        let control = connect_pool(&control_config, PoolLimits::default())
            .await
            .map_err(|_| invalid("EZZE_DATABASE_UNAVAILABLE"))?;
        let holding = connect_pool(&holding_config, PoolLimits::default())
            .await
            .map_err(|_| invalid("EZZE_DATABASE_UNAVAILABLE"))?;
        Self::authenticate(control, holding, h, credentials).await
    }
    async fn authenticate(
        control: DatabasePool,
        holding: DatabasePool,
        h: &Value,
        credentials: &Value,
    ) -> Result<Self, BusinessError> {
        let clock = Arc::new(SystemAccountClock);
        let secrets = Arc::new(SystemAuthenticationSecrets);
        let holding_id = HoldingId::new("h004")?;
        let audience = format!("holding:development:h004:{HOST}");
        let policy = AccountPolicy {
            account_origin: "https://account-dev-erpx.jesadakorn.com".into(),
            account_host: "account-dev-erpx.jesadakorn.com".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: format!("https://{HOST}"),
                host: HOST.into(),
                audience: audience.clone(),
            }],
            products: vec![],
        };
        let registry = Arc::new(ConfiguredHoldingRegistry::new(
            &policy,
            vec![ConfiguredAccountHolding {
                holding_id: holding_id.clone(),
                slug: "ezze".into(),
                write_binding: text(h, "writeBinding")?.into(),
                read_binding: text(h, "readBinding")?.into(),
                files_binding: text(h, "filesBinding")?.into(),
            }],
        )?);
        let mut writers = BTreeMap::new();
        writers.insert(
            holding_id.clone(),
            AccountHoldingWriter {
                write_binding: text(h, "writeBinding")?.into(),
                pool: holding.clone(),
            },
        );
        let invalidation = Arc::new(PostgresAccountWorkContextInvalidation::new(
            writers,
            clock.clone(),
        )?);
        let repository = Arc::new(PostgresAccountRepository::from_control_database(
            control.clone(),
            "development".into(),
            true,
            invalidation,
            clock.clone(),
            registry.clone(),
        )?);
        let auth = AccountAuthentication::new(
            policy.clone(),
            repository,
            Arc::new(Argon2Passwords::new(1)?),
            secrets.clone(),
            clock.clone(),
        )?;
        let signed = auth
            .sign_in(
                text(credentials, "email")?,
                text(credentials, "password")?.to_owned(),
                &PresentedSecrets {
                    browser: None,
                    active: None,
                    saved: vec![],
                },
                None,
            )
            .await?;
        let user_id = signed.result.session.user.id.clone();
        if credentials
            .get("userId")
            .and_then(Value::as_str)
            .is_some_and(|id| id != user_id)
        {
            return Err(invalid("EZZE_ACCOUNT_CHANGED"));
        }
        let presented = PresentedSecrets {
            browser: signed.browser_secret,
            active: Some(signed.session_secret),
            saved: vec![],
        };
        let sso_policy = SsoPolicy::new(policy.clone())?;
        let sso = AccountSso::new(
            sso_policy.clone(),
            Arc::new(PostgresAccountSso::from_control_database(
                control.clone(),
                sso_policy,
                clock.clone(),
                registry.clone(),
            )),
            Arc::new(SystemSsoCryptography),
            secrets.clone(),
            clock.clone(),
        );
        let start = sso.start(&audience, Some("/pos?company=ezze")).await?;
        let grant = sso
            .authorize(
                start.transaction_id,
                &start.state,
                start.challenge,
                &presented,
            )
            .await?
            .ok_or_else(|| invalid("EZZE_ACCOUNT_SIGN_IN_REQUIRED"))?;
        let child = sso
            .consume(&audience, &grant.code, &start.state, start.browser_cookie)
            .await?;
        let proof = DeviceProof {
            browser: None,
            active: Some(secrets.digest(SecretPurpose::Session, &child.token)),
            saved: vec![],
        };
        let inspector = HoldingWorkContextInspector::new(
            control.clone(),
            holding.clone(),
            holding_id.clone(),
            policy.clone(),
            clock.clone(),
            registry.clone(),
        )?;
        let request = HoldingWorkspaceRequest {
            company_id: CompanyId::new(COMPANY)?,
            branch_slug: None,
            department_slug: None,
            expected: None,
            mutation: false,
        };
        let selected = native_work_roles::execute(
            &inspector,
            HOST,
            proof.clone(),
            request.clone(),
            clock.clone(),
            WorkRoleAction::Initialize,
        )
        .await
        .map_err(business)?;
        let selected = selected
            .selection
            .ok_or_else(|| invalid("EZZE_OWNER_ASSIGNMENT_REQUIRED"))?;
        let selection = HoldingWorkspaceRequest {
            expected: Some(ExpectedWorkSelection {
                revision: selected.revision,
                assignment_id: AssignmentId::new(
                    selected
                        .assignment_id
                        .ok_or_else(|| invalid("EZZE_OWNER_ASSIGNMENT_REQUIRED"))?,
                )?,
                assignment_version: selected
                    .assignment_version
                    .ok_or_else(|| invalid("EZZE_OWNER_ASSIGNMENT_REQUIRED"))?,
            }),
            mutation: true,
            ..request
        };
        let authorizer = Arc::new(HoldingWorkAuthorizer::new(
            control,
            holding,
            holding_id.clone(),
            policy,
            clock.clone(),
            registry,
        )?);
        let pos = PosService::new(
            authorizer.clone(),
            PosConfiguration::new(holding_id, CompanyId::new(COMPANY)?),
            clock.clone(),
        );
        Ok(Self {
            authorizer,
            pos,
            proof,
            selection,
            user_id,
            clock,
        })
    }
    async fn transaction<T: Send + 'static, F>(&self, f: F) -> Result<T, BusinessError>
    where
        F: for<'a> Fn(
                &'a mut PgConnection,
                &'a AuthorizedWorkContext,
            ) -> PgWorkFuture<'a, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        self.authorizer
            .execute_with_sources(
                HOST,
                self.proof.clone(),
                self.selection.clone(),
                WorkAuthorizationRequest {
                    permission: "pos.configure".into(),
                    module: Some("pos".into()),
                    destination: "pos".into(),
                    api: true,
                },
                SeedSources,
                f,
            )
            .await
            .map_err(business)
    }
    async fn command(
        &self,
        name: &str,
        input: &Value,
        identity: &str,
    ) -> Result<Value, BusinessError> {
        let op = PosOperation::parse(name).ok_or_else(|| invalid("EZZE_POS_COMMAND_INVALID"))?;
        let command = PosCommand::parse(op, CommandKey::new(key(identity))?, input)?;
        let response = self
            .pos
            .command(HOST, self.proof.clone(), self.selection.clone(), command)
            .await
            .map_err(business)?;
        serde_json::to_value(response.data).map_err(|_| invalid("EZZE_POS_ACK_INVALID"))
    }
}

fn read_actor(current: &AuthorizedWorkContext) -> erpx_pos_server::public::read::PosReadActor {
    erpx_pos_server::public::read::PosReadActor {
        user_id: current.user_id().as_str().into(),
        company_id: current.selection().workspace().company_id.clone(),
        branch_id: None,
        department_id: None,
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    }
}
fn finance_actor(
    current: &AuthorizedWorkContext,
) -> Result<
    erpx_finance_server::public::sales_invoice_create::SalesInvoiceCommandActor,
    BusinessError,
> {
    let a = current.selection().assignment();
    let w = current.selection().workspace();
    Ok(
        erpx_finance_server::public::sales_invoice_create::SalesInvoiceCommandActor {
            user_id: current.user_id().as_str().into(),
            assignment_id: a.id.as_str().into(),
            role: a.role.clone(),
            session_id: current.session_id().as_str().into(),
            revision: current.selection().revision(),
            assignment_version: a.version,
            company_id: w.company_id.as_str().into(),
            branch_id: None,
            department_id: None,
            scope_kind: match a.scope_kind {
                erpx_identity_access_server::public::work_context::WorkScopeKind::Holding => {
                    "holding"
                }
                erpx_identity_access_server::public::work_context::WorkScopeKind::Branch => {
                    "branch"
                }
                erpx_identity_access_server::public::work_context::WorkScopeKind::Department => {
                    "department"
                }
            }
            .into(),
            scope_node_id: a
                .scope_node_id
                .as_ref()
                .map(|id| id.as_str())
                .unwrap_or("")
                .into(),
            iam_json: serde_json::to_string(
                &erpx_identity_access_server::public::command_metadata::project_command_iam(
                    current,
                )?,
            )
            .map_err(|_| invalid("EZZE_AUTHORITY_INVALID"))?,
        },
    )
}
const ACCOUNTS: &[(&str, &str, &str, &str)] = &[
    ("cash", "1000", "Cash", "asset"),
    ("bank", "1010", "Bank deposits", "asset"),
    ("edc", "1020", "EDC clearing", "asset"),
    ("stripe", "1030", "Stripe clearing", "asset"),
    ("receivable", "1100", "POS receivables", "asset"),
    ("inventory", "1200", "Inventory", "asset"),
    ("wip", "1210", "Kitchen work in progress", "asset"),
    ("advance", "2000", "Customer advances", "liability"),
    ("outputTax", "2100", "Output tax", "liability"),
    ("refund", "2200", "Customer refunds payable", "liability"),
    ("disputes", "2300", "Disputes pending", "asset"),
    ("revenue", "4000", "Restaurant sales", "revenue"),
    ("cogs", "5000", "Cost of sales", "expense"),
    ("waste", "5010", "Kitchen waste", "expense"),
    ("fees", "5020", "Fees and losses", "expense"),
    ("cashDifference", "5030", "Cash variance", "expense"),
    ("cashTransfer", "1040", "Cash drawer transfers", "asset"),
    ("payable", "2400", "Trade payables", "liability"),
    ("inputTax", "1300", "Input tax", "asset"),
    ("clearing", "1400", "Inventory clearing", "asset"),
];
#[derive(Clone, Copy)]
struct Ingredient {
    slug: &'static str,
    name: &'static str,
    unit: &'static str,
    quantity: &'static str,
    cost: &'static str,
}
const INGREDIENTS: &[Ingredient] = &[
    Ingredient {
        slug: "rice",
        name: "DEMO rice — confirm recipe and cost",
        unit: "kg",
        quantity: "200",
        cost: "3.00",
    },
    Ingredient {
        slug: "fish",
        name: "DEMO fish mix — confirm recipe and cost",
        unit: "kg",
        quantity: "100",
        cost: "18.00",
    },
    Ingredient {
        slug: "vegetables",
        name: "DEMO vegetable mix — confirm recipe and cost",
        unit: "kg",
        quantity: "100",
        cost: "4.00",
    },
    Ingredient {
        slug: "nori",
        name: "DEMO nori — confirm recipe and cost",
        unit: "sheet",
        quantity: "1000",
        cost: "0.15",
    },
    Ingredient {
        slug: "pantry",
        name: "DEMO kitchen portion — confirm recipe and cost",
        unit: "portion",
        quantity: "1000",
        cost: "2.00",
    },
    Ingredient {
        slug: "drink",
        name: "DEMO packaged beverage — confirm actual purchase cost",
        unit: "bottle",
        quantity: "1000",
        cost: "2.00",
    },
];
fn ingredient_id(slug: &str) -> String {
    format!("ezze-demo-ingredient-{slug}")
}
async fn owner_bootstrap(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: i64,
) -> Result<Value, Error> {
    use erpx_commerce_server::public::{
        owner_write::{PgOwnerWrite, execute_owner_write as commerce_write},
        pos_catalog::*,
        wave2::{PgWarehouseSave, save_warehouse},
    };
    use erpx_finance_server::public::finance_setup::*;
    use erpx_organization_server::public::{
        PgOrganizationReader, WorkspaceRouteQuery,
        organization_owner_write::{OwnerWriteActor, execute_owner_write as organization_write},
        read_company_context, resolve_workspace,
    };
    current.require_permission("finance.write")?;
    if current.selection().workspace().company_id.as_str() != COMPANY
        || current.selection().workspace().branch_id.is_some()
    {
        return Err(invalid("EZZE_COMPANY_OWNER_REQUIRED").into());
    }
    let company = CompanyId::new(COMPANY)?;
    let actor = finance_actor(current)?;
    {
        let mut reader = PgOrganizationReader::new(HoldingId::new("h004")?, &mut *c);
        let company_context = read_company_context(&mut reader, &company).await?;
        if company_context.company().slug != "ezze" {
            return Err(invalid("EZZE_COMPANY_CHANGED").into());
        }
        let branch = resolve_workspace(
            &mut reader,
            &WorkspaceRouteQuery::new(Some("main".into()), None, Some("ezze".into()))?,
        )
        .await?;
        if let Some(branch) = branch {
            if branch.branch().map(|b| b.id.as_str()) != Some(BRANCH) {
                return Err(invalid("EZZE_BRANCH_CHANGED").into());
            }
        } else {
            current.require_permission("organization.manage")?;
            organization_write(
                c,
                &company,
                &OwnerWriteActor {
                    user_id: actor.user_id.clone(),
                    assignment_id: actor.assignment_id.clone(),
                    company_id: company.clone(),
                    authority_json: actor.iam_json.clone(),
                },
                "node_create",
                &[
                    json!(BRANCH),
                    json!("branch"),
                    json!("main"),
                    json!("Ezze Sushi Main"),
                    json!(COMPANY),
                    json!(COMPANY),
                    json!(BRANCH),
                ],
                &key("branch.create"),
                now,
            )
            .await?;
        }
    }
    let owned = erpx_pos_server::public::read::PgPosWorkspaceRead::new(&mut *c)
        .backoffice_owned(
            &read_actor(current),
            erpx_pos_server::public::read::PosWorkspaceTab::Settings,
            &[],
        )
        .await?;
    let mut mappings: Value = owned
        .settings
        .as_ref()
        .and_then(|s| s["accounts_json"].as_str())
        .map(serde_json::from_str)
        .transpose()
        .map_err(|_| invalid("EZZE_EXISTING_SETTINGS_INVALID"))?
        .unwrap_or(json!({}));
    let setup = read_finance_setup(c, COMPANY, now).await?;
    let chart_id = if let Some(id) = mappings["chartId"].as_str() {
        let chart = setup
            .charts
            .iter()
            .find(|x| x["id"] == id)
            .ok_or_else(|| invalid("EZZE_CHART_CHANGED"))?;
        if chart["base_currency"] != "USD" {
            return Err(invalid("EZZE_CHART_CURRENCY_CHANGED").into());
        }
        id.to_owned()
    } else if let Some(chart) = setup
        .charts
        .iter()
        .find(|x| x["name"] == "Ezze USD demo" && x["base_currency"] == "USD")
    {
        text(chart, "id")?.into()
    } else {
        create_chart(
            c,
            &actor,
            &CommandKey::new(key("chart.create"))?,
            &CreateChartInput {
                name: "Ezze USD demo".into(),
                base_currency: "USD".into(),
                accounting_basis: "Demo accrual — confirm".into(),
            },
            now,
        )
        .await?
        .id
    };
    mappings["chartId"] = json!(chart_id);
    let chart = read_chart_accounts(c, COMPANY, &chart_id).await?;
    for (name, code, label, category) in ACCOUNTS {
        if let Some(id) = mappings[*name].as_str() {
            if !chart
                .accounts
                .iter()
                .any(|a| a["id"] == id && a["category"] == *category && a["status"] == "active")
            {
                return Err(invalid("EZZE_ACCOUNT_MAPPING_CHANGED").into());
            }
            continue;
        }
        let id =
            if let Some(a) = chart.accounts.iter().find(|a| {
                a["code"] == *code && a["category"] == *category && a["status"] == "active"
            }) {
                text(a, "id")?.to_owned()
            } else {
                create_account(
                    c,
                    &actor,
                    &CommandKey::new(key(&format!("account.{name}")))?,
                    &CreateAccountInput {
                        chart_id: chart_id.clone(),
                        code: code.to_string(),
                        name: label.to_string(),
                        category: category.to_string(),
                        parent_id: None,
                        currency: Some("USD".into()),
                        is_control: *name == "bank",
                        control_kind: if *name == "bank" { "bank" } else { "none" }.into(),
                    },
                    now,
                )
                .await?
                .id
            };
        mappings[*name] = json!(id);
    }
    let year = time::OffsetDateTime::from_unix_timestamp(now / 1000)
        .map_err(|_| invalid("EZZE_CLOCK_INVALID"))?
        .year();
    for y in [year - 1, year, year + 1] {
        let start = format!("{y:04}-01-01");
        let end = format!("{y:04}-12-31");
        if !chart.periods.iter().any(|p| {
            p["start_date"]
                .as_str()
                .is_some_and(|d| d <= start.as_str())
                && p["end_date"].as_str().is_some_and(|d| d >= end.as_str())
        }) {
            create_period(
                c,
                &actor,
                &CommandKey::new(key(&format!("period.{y}")))?,
                &CreatePeriodInput {
                    name: format!("Ezze {y}"),
                    start_date: start,
                    end_date: end,
                },
                now,
            )
            .await?;
        }
    }
    if let Some(settings) = read_pos_backoffice_settings(c, &company).await? {
        if settings["currency"] != "USD" || settings["chart_id"] != chart_id {
            return Err(invalid("EZZE_COMMERCE_MAPPING_CHANGED").into());
        }
        for (field, key) in [
            ("cash_account_id", "cash"),
            ("receivable_account_id", "receivable"),
            ("revenue_account_id", "revenue"),
            ("inventory_account_id", "inventory"),
            ("cogs_account_id", "cogs"),
            ("output_tax_account_id", "outputTax"),
        ] {
            if settings[field] != mappings[key] {
                return Err(invalid("EZZE_COMMERCE_MAPPING_CHANGED").into());
            }
        }
    } else {
        let values = vec![
            json!(COMPANY),
            json!(chart_id),
            json!("USD"),
            mappings["receivable"].clone(),
            mappings["payable"].clone(),
            mappings["revenue"].clone(),
            mappings["inventory"].clone(),
            mappings["clearing"].clone(),
            mappings["cogs"].clone(),
            mappings["inputTax"].clone(),
            mappings["outputTax"].clone(),
            mappings["cash"].clone(),
        ];
        commerce_write(
            &actor.user_id,
            &json!({"kind":"settings.initialize","recordId":COMPANY,"values":values}),
            Some(&CommandKey::new(key("commerce.settings"))?),
            &mut PgOwnerWrite::new(&mut *c, COMPANY),
            TimestampMillis::new(now),
        )
        .await?;
    }
    let warehouses = read_pos_front_warehouses(c, &company, None).await?;
    if let Some(w) = warehouses.iter().find(|w| w.id == WAREHOUSE) {
        if w.branch_id != BRANCH {
            return Err(invalid("EZZE_WAREHOUSE_CHANGED").into());
        }
    } else {
        save_warehouse(&actor.user_id,&json!({"record":WAREHOUSE,"companyId":COMPANY,"branchId":BRANCH,"code":"MAIN","name":"Ezze Main","status":"active","now":now,"actorId":actor.user_id}),Some(&CommandKey::new(key("warehouse.create"))?),&mut PgWarehouseSave::new(&mut *c,COMPANY),TimestampMillis::new(now)).await?;
    }
    let fixture = read_fixture()?;
    let existing = read_pos_catalogue_settings_products(c, &company).await?;
    for i in fixture["items"].as_array().unwrap() {
        let sku = text(i, "sku")?;
        if existing.iter().any(|p| p.sku == sku) {
            continue;
        }
        let price = i["priceMinor"].as_i64().unwrap_or(1095);
        let id = format!("ezze-menu-{}", key(sku));
        commerce_write(&actor.user_id,&json!({"kind":"product.create","recordId":id,"values":[id,COMPANY,sku,text(i,"name")?,"portion","none","service",price,0,"active"]}),Some(&CommandKey::new(key(&format!("menu.{sku}")))?),&mut PgOwnerWrite::new(&mut *c,COMPANY),TimestampMillis::new(now)).await?;
    }
    for i in INGREDIENTS {
        let id = ingredient_id(i.slug);
        let sku = format!("EZZE-DEMO-INGREDIENT-{}", i.slug.to_ascii_uppercase());
        if existing.iter().any(|p| p.sku == sku) {
            continue;
        }
        commerce_write(&actor.user_id,&json!({"kind":"product.create","recordId":id,"values":[id,COMPANY,sku,i.name,i.unit,"none","goods",0,0,"active"]}),Some(&CommandKey::new(key(&format!("ingredient.{}",i.slug)))?),&mut PgOwnerWrite::new(&mut *c,COMPANY),TimestampMillis::new(now)).await?;
    }
    Ok(
        json!({"accounts":mappings,"settings":owned.settings,"registers":owned.registers,"tables":owned.tables}),
    )
}

fn recipe(item: &Value) -> Value {
    let category = item["category"].as_str().unwrap_or("").to_ascii_lowercase();
    let name = item["name"].as_str().unwrap_or("").to_ascii_lowercase();
    let part = |slug: &str, qty: i64| json!({"productId":ingredient_id(slug),"quantityMilli":qty});
    if ["sake", "beer", "wine", "beverages", "happy hour drinks"].contains(&category.as_str()) {
        return json!([part("drink", 1000)]);
    }
    if category.contains("roll") {
        return json!([part("rice", 150), part("fish", 80), part("nori", 1000)]);
    }
    if category.contains("sashimi") {
        return json!([part("fish", 150)]);
    }
    if category == "sushi" {
        return json!([part("rice", 50), part("fish", 50)]);
    }
    if category == "poke" {
        return json!([part("vegetables", 100)]);
    }
    if category == "lunch" {
        return json!([part("vegetables", 80)]);
    }
    if name.contains("rice") {
        return json!([part("rice", 150)]);
    }
    if category == "salads" {
        return json!([part("vegetables", 150)]);
    }
    json!([part("pantry", 1000)])
}
fn options(item: &Value, fixture: &Value) -> Result<Value, BusinessError> {
    let Some(groups) = item.get("optionGroups").and_then(Value::as_array) else {
        return Ok(json!([]));
    };
    let mut groups = groups.clone();
    for g in &mut groups {
        let fish_group = matches!(
            g.get("id").and_then(Value::as_str),
            Some("fish" | "extra-fish")
        );
        for choice in g["choices"]
            .as_array_mut()
            .ok_or_else(|| invalid("EZZE_OPTIONS_INVALID"))?
        {
            let sku = choice
                .get("productSku")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if let Some(o) = choice.as_object_mut() {
                o.remove("productSku");
            }
            if let Some(sku) = sku {
                let selected = fixture["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|i| i["sku"] == sku)
                    .ok_or_else(|| invalid("EZZE_OPTIONS_INVALID"))?;
                choice["ingredients"] = recipe(selected);
            } else if fish_group {
                choice["ingredients"] =
                    json!([{"productId":ingredient_id("fish"),"quantityMilli":80}]);
            }
        }
    }
    Ok(json!({"version":2,"groups":groups}))
}
fn schedule(item: &Value) -> Value {
    let mut schedule = json!({"demoDefault":true,"provenance":PROVENANCE});
    if item["availability"]["schedule"] == "happy-hour" {
        schedule["profileId"] = json!("happy-hour");
    }
    if item["availability"]["endsAtLocal"] == "15:00" {
        schedule["availableUntilLocal"] = json!("15:00");
    }
    if item["sku"] == "EZZE-LUNCH-SET-D" {
        schedule["disabled"] = json!(true);
        schedule["provenance"] = json!(
            "Lunch Set D: published $1 roll surcharge scope needs restaurant confirmation. Demo recipe is editable; enable after confirming the option price rule."
        );
    }
    if item["sku"] == "EZZE-APPETIZERS-FRIED-CALAMARI" {
        schedule["provenance"] = json!(
            "Demo price USD 10.95 and demo recipe — pending restaurant confirmation; editable in POS catalogue settings."
        );
    }
    schedule
}
async fn recorded_command(
    session: &SeedSession,
    state: &mut SeedState,
    path: &Path,
    name: &str,
    operation: &str,
    input: Value,
) -> Result<Value, BusinessError> {
    if let Some(saved) = state.commands.get(name) {
        if saved.operation != operation {
            return Err(invalid("EZZE_SEED_COMMAND_CHANGED"));
        }
        if let Some(result) = &saved.result {
            return Ok(result.clone());
        }
    } else {
        state.commands.insert(
            name.into(),
            SeedCommand {
                operation: operation.into(),
                input,
                result: None,
            },
        );
        save_state(path, state)?;
    }
    let pending = &state.commands[name];
    let result = session
        .command(&pending.operation, &pending.input, name)
        .await?;
    state.commands.get_mut(name).unwrap().result = Some(result.clone());
    save_state(path, state)?;
    Ok(result)
}
async fn seed_pos(
    session: &SeedSession,
    state: &mut SeedState,
    path: &Path,
    bootstrap: &Value,
) -> Result<String, BusinessError> {
    if bootstrap["settings"].is_null() {
        let mut accounts = bootstrap["accounts"]
            .as_object()
            .ok_or_else(|| invalid("EZZE_ACCOUNTS_REQUIRED"))?
            .clone();
        for k in ["payable", "inputTax", "clearing"] {
            accounts.remove(k);
        }
        recorded_command(session,state,path,"pos.settings","accounting.prepare",json!({"enabled":true,"currency":"USD","timezone":"America/Los_Angeles","cashierDiscountBps":0,"accounts":accounts,"expectedVersion":0})).await?;
    } else if bootstrap["settings"]["currency"] != "USD"
        || bootstrap["settings"]["timezone"] != "America/Los_Angeles"
    {
        return Err(invalid("EZZE_EXISTING_SETTINGS_CHANGED"));
    }
    let source = session
        .pos
        .catalogue_settings(HOST, session.proof.clone(), {
            let input = session.selection.clone();
            move || Ok(input)
        })
        .await
        .map_err(business)?
        .data;
    let register = if let Some(r) = source
        .registers
        .iter()
        .find(|r| r["warehouse_id"] == WAREHOUSE)
    {
        text(r, "id")?.to_owned()
    } else {
        let r=recorded_command(session,state,path,"pos.register","register.save",json!({"warehouseId":WAREHOUSE,"name":"Ezze Main","mode":"restaurant","active":true,"expectedVersion":0})).await?;
        text(&r, "id")?.to_owned()
    };
    let source = serde_json::to_value(source).map_err(|_| invalid("EZZE_READ_INVALID"))?;
    let fixture = read_fixture()?;
    let defaults: Value =
        serde_json::from_str(include_str!("../../fixtures/pos/ezze-demo-defaults.json"))
            .map_err(|_| invalid("EZZE_DEFAULTS_INVALID"))?;
    let settings = bootstrap.get("settings").filter(|s| !s.is_null());
    let mut profiles = settings
        .and_then(|s| s["catalogue_schedules_json"].as_str())
        .map(serde_json::from_str::<Value>)
        .transpose()
        .map_err(|_| invalid("EZZE_PROFILE_INVALID"))?
        .unwrap_or(json!({}));
    if profiles.get("happy-hour").is_none() {
        let accepted = defaults["defaults"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["field"] == "happyHourSchedule")
            .ok_or_else(|| invalid("EZZE_DEFAULTS_INVALID"))?;
        let v = &accepted["value"];
        profiles["happy-hour"] = json!({"daysOfWeek":v["daysOfWeek"],"availableFromLocal":v["fromLocal"],"availableUntilLocal":v["untilLocal"],"demoDefault":true,"provenance":"Demo default — pending restaurant confirmation. Happy Hour Mon–Fri 15:00–18:00 Company local time; editable in settings."});
        recorded_command(
            session,
            state,
            path,
            "pos.schedules",
            "settings.schedules",
            json!({"profiles":profiles,"expectedVersion":source["settingsVersion"]}),
        )
        .await?;
    }
    for item in fixture["items"].as_array().unwrap() {
        let sku = text(item, "sku")?;
        let name = format!("pos.catalogue.{sku}");
        if state.commands.contains_key(&name) {
            recorded_command(session, state, path, &name, "catalog.save", Value::Null).await?;
            continue;
        }
        let product = source["products"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["sku"] == sku)
            .ok_or_else(|| invalid("EZZE_MENU_PRODUCT_REQUIRED"))?;
        // Existing user recipes are authoritative. Only fill an empty bootstrap
        // recipe; reruns retain both the source and any restaurant edits.
        let old_recipe = product["recipe_json"].as_str().unwrap_or("[]");
        if old_recipe != "[]" && old_recipe != "" {
            continue;
        }
        let modifiers = options(item, &fixture)?;
        let mut body = json!({"productId":product["id"],"barcode":product["barcode"].as_str().unwrap_or(""),"category":text(item,"category")?,"kind":"recipe","station":if ["Sake","Beer","Wine","Beverages","Happy Hour Drinks"].contains(&item["category"].as_str().unwrap_or("")){"Bar"}else{"Kitchen"},"recipe":recipe(item),"modifiers":modifiers,"schedule":schedule(item),"taxInclusive":product["tax_inclusive"].as_bool().unwrap_or(false),"enabled":product["enabled"].as_bool().unwrap_or(true),"registerIds":[register],"expectedVersion":product["catalog_version"]});
        if sku == "EZZE-APPETIZERS-FRIED-CALAMARI" && product["price_minor"].as_i64() == Some(0) {
            body["priceMinor"] = json!(1095);
            body["expectedProductVersion"] = product["version"].clone();
        }
        recorded_command(session, state, path, &name, "catalog.save", body).await?;
    }
    for table in 1..=12 {
        let name = format!("Table {table}");
        if bootstrap["tables"].as_array().is_some_and(|tables| {
            tables
                .iter()
                .any(|t| t["name"] == name && t["register_id"] == register)
        }) {
            continue;
        }
        recorded_command(
            session,
            state,
            path,
            &format!("pos.table.{table}"),
            "table.create",
            json!({"registerId":register,"name":name,"seats":4}),
        )
        .await?;
    }
    Ok(register)
}

#[derive(Clone)]
struct StockReadSources;
impl HoldingWorkSourcePreparation for StockReadSources {
    fn prepare<'a>(&'a self, c: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            erpx_commercial_server::public::purchases::lock_commercial_authority_sources(c).await?;
            erpx_inventory_server::public::counts::lock_count_sources(c).await?;
            erpx_finance_server::public::finance_setup::lock_finance_setup_sources(c).await?;
            erpx_finance_server::public::journal_detail::lock_journal_detail_sources(c).await?;
            erpx_inventory_server::public::availability_read::lock_availability_sources(c).await?;
            Ok(())
        })
    }
}
impl SeedSession {
    async fn stock_transaction<T: Send + 'static, F>(&self, f: F) -> Result<T, BusinessError>
    where
        F: for<'a> Fn(
                &'a mut PgConnection,
                &'a AuthorizedWorkContext,
            ) -> PgWorkFuture<'a, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        self.authorizer
            .execute_with_sources(
                HOST,
                self.proof.clone(),
                self.selection.clone(),
                WorkAuthorizationRequest {
                    permission: "inventory.read".into(),
                    module: Some("inventory".into()),
                    destination: "inventory".into(),
                    api: true,
                },
                StockReadSources,
                f,
            )
            .await
            .map_err(business)
    }
    async fn stock(&self) -> Result<Value, BusinessError> {
        self.stock_transaction(|c, _current| {
            Box::pin(async move {
                let rows = erpx_inventory_server::public::availability_read::read_availability(
                    c,
                    COMPANY,
                    Some(BRANCH),
                )
                .await?;
                let rows: Vec<_> = rows
                    .into_iter()
                    .filter(|r| {
                        INGREDIENTS
                            .iter()
                            .any(|i| r.product_id == ingredient_id(i.slug))
                            && r.warehouse_id == WAREHOUSE
                    })
                    .collect();
                serde_json::to_value(rows).map_err(|_| invalid("EZZE_STOCK_READ_INVALID").into())
            })
        })
        .await
    }
    async fn verify_posted_count(
        &self,
        count: String,
        journal: String,
    ) -> Result<Value, BusinessError> {
        self.stock_transaction(move|c,current|{let count=count.clone();let journal=journal.clone();Box::pin(async move{
   current.require_permission("finance.read")?;
   let (record,lines)=erpx_inventory_server::public::counts::read_count_transition_source(c,COMPANY,Some(BRANCH),&count).await?;
   if record.status!="posted"||record.warehouse_id!=WAREHOUSE||lines.len()!=INGREDIENTS.len(){return Err(invalid("EZZE_COUNT_NOT_POSTED").into());}
   let actor=erpx_finance_server::public::FinanceActor{user_id:current.user_id().clone(),holding_id:current.holding_id().clone(),company_id:current.selection().workspace().company_id.clone(),assignment_id:current.selection().assignment().id.clone()};
   let detail=erpx_finance_server::public::journal_detail::read_journal_detail(c,&actor,&erpx_platform_shared_server::public::RecordId::new(journal.clone())?).await?;
   use erpx_finance_server::public::journal_detail::FinanceLedgerValue;
   if detail.detail().journal.get("status")!=Some(&FinanceLedgerValue::Text("posted".into())){return Err(invalid("EZZE_STOCK_JOURNAL_NOT_POSTED").into());}
   detail.require_current(c).await?;
   Ok(json!({"countId":count,"countStatus":record.status,"journalId":journal,"journalStatus":"posted"}))
  })}).await
    }
}

async fn recorded_count(
    session: &SeedSession,
    state: &mut SeedState,
    path: &Path,
    name: &str,
    operation: &str,
    input: Value,
) -> Result<Value, BusinessError> {
    use erpx_inventory_server::public::{
        counts::CountSaveInput, service_initial_physical_count::CountAction,
    };
    use erpx_platform_composition::inventory_count_commands::{
        CountTransitionInput, InventoryCountCommand,
    };
    use erpx_workflow_server::public::commands::CommandJson;
    if let Some(saved) = state.commands.get(name) {
        if saved.operation != operation {
            return Err(invalid("EZZE_SEED_COMMAND_CHANGED"));
        }
        if let Some(result) = &saved.result {
            return Ok(result.clone());
        }
    } else {
        state.commands.insert(
            name.into(),
            SeedCommand {
                operation: operation.into(),
                input,
                result: None,
            },
        );
        save_state(path, state)?;
    }
    let command = &state.commands[name];
    let service = InventoryCountCommand {
        authorizer: session.authorizer.clone(),
        holding: HoldingId::new("h004")?,
        company: CompanyId::new(COMPANY)?,
        catalogue: Arc::new(
            erpx_commercial_server::public::purchases::current_package_catalogue()?,
        ),
        clock: session.clock.clone(),
        environment: None,
        files_features: None,
    };
    let selection = session.selection.clone();
    let wire = CommandJson::from_serializable(&command.input)?;
    let response = if command.operation == "inventory.count.create" {
        let parsed: CountSaveInput = serde_json::from_value(command.input.clone())
            .map_err(|_| invalid("EZZE_COUNT_INPUT_INVALID"))?;
        service
            .save(
                HOST,
                session.proof.clone(),
                move || Ok(selection),
                None,
                parsed,
                None,
                wire,
                CommandKey::new(key(name))?,
            )
            .await
            .map_err(business)?
    } else {
        let action = match command.operation.as_str() {
            "inventory.count.submit" => CountAction::Submit,
            "inventory.count.approve" => CountAction::Approve,
            "inventory.count.post" => CountAction::Post,
            _ => return Err(invalid("EZZE_COUNT_OPERATION_INVALID")),
        };
        let body = &command.input["input"];
        let parsed: CountTransitionInput = serde_json::from_value(body.clone())
            .map_err(|_| invalid("EZZE_COUNT_INPUT_INVALID"))?;
        service
            .transition(
                HOST,
                session.proof.clone(),
                move || Ok(selection),
                text(&command.input, "id")?.into(),
                action,
                parsed,
                CommandJson::from_serializable(body)?,
                CommandKey::new(key(name))?,
            )
            .await
            .map_err(business)?
    };
    let result: Value = serde_json::from_str(response.as_str())
        .map_err(|_| invalid("EZZE_COUNT_RESULT_INVALID"))?;
    state.commands.get_mut(name).unwrap().result = Some(result.clone());
    save_state(path, state)?;
    Ok(result)
}
async fn seed_stock(
    maker: &SeedSession,
    reviewer: Option<&SeedSession>,
    state: &mut SeedState,
    path: &Path,
) -> Result<Value, BusinessError> {
    if let Some(result) = state
        .commands
        .get("stock.initial.post")
        .and_then(|c| c.result.as_ref())
    {
        return Ok(result.clone());
    }
    if !state.commands.contains_key("stock.initial.create") {
        let stock = maker.stock().await?;
        if stock.as_array().is_some_and(|rows| {
            rows.iter().any(|r| {
                r["quantityMilli"].as_i64() != Some(0) || r["valueMinor"].as_i64() != Some(0)
            })
        }) {
            return Err(invalid("EZZE_EXISTING_STOCK_REQUIRES_REVIEW"));
        }
    }
    let day = maker
        .pos
        .workspace(
            HOST,
            maker.proof.clone(),
            {
                let s = maker.selection.clone();
                move || Ok(s)
            },
            erpx_pos_server::public::read::PosWorkspaceQuery::default(),
        )
        .await
        .map_err(business)?
        .data;
    let count_date = text(&day, "businessDate")?;
    let lines:Vec<Value>=INGREDIENTS.iter().map(|i|json!({"productId":ingredient_id(i.slug),"countedQuantity":i.quantity,"unitCost":i.cost})).collect();
    let create = recorded_count(
        maker,
        state,
        path,
        "stock.initial.create",
        "inventory.count.create",
        json!({"warehouseId":WAREHOUSE,"countDate":count_date,"reason":format!("DemoOpeningStock: {PROVENANCE}"),"lines":lines}),
    )
    .await?;
    let id = text(&create, "id")?;
    let submit = recorded_count(
        maker,
        state,
        path,
        "stock.initial.submit",
        "inventory.count.submit",
        json!({"id":id,"input":{"expectedVersion":create["version"]}}),
    )
    .await?;
    let reviewer = reviewer.ok_or_else(|| invalid("EZZE_INDEPENDENT_STOCK_REVIEWER_REQUIRED"))?;
    if maker.user_id == reviewer.user_id {
        return Err(invalid("EZZE_INDEPENDENT_STOCK_REVIEWER_REQUIRED"));
    }
    let approved = recorded_count(
        reviewer,
        state,
        path,
        "stock.initial.approve",
        "inventory.count.approve",
        json!({"id":id,"input":{"expectedVersion":submit["version"]}}),
    )
    .await?;
    recorded_count(
        reviewer,
        state,
        path,
        "stock.initial.post",
        "inventory.count.post",
        json!({"id":id,"input":{"expectedVersion":approved["version"]}}),
    )
    .await
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SeedState {
    version: u8,
    company_id: String,
    fixture_sha256: String,
    commands: BTreeMap<String, SeedCommand>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SeedCommand {
    operation: String,
    input: Value,
    result: Option<Value>,
}
fn save_state(path: &Path, state: &SeedState) -> Result<(), BusinessError> {
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let bytes = serde_json::to_vec_pretty(state).map_err(|_| invalid("EZZE_STATE_INVALID"))?;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .map_err(|_| invalid("EZZE_STATE_WRITE_REQUIRED"))?;
    f.write_all(&bytes)
        .and_then(|_| f.sync_all())
        .map_err(|_| invalid("EZZE_STATE_WRITE_REQUIRED"))?;
    fs::rename(temp, path).map_err(|_| invalid("EZZE_STATE_WRITE_REQUIRED"))?;
    Ok(())
}

struct SeedLock(PathBuf);
impl Drop for SeedLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
async fn run() -> Result<(), BusinessError> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.as_slice() == ["--plan"] {
        let f = read_fixture()?;
        println!(
            "{}",
            json!({"holding":"h004","company":COMPANY,"currency":"USD","timezone":"America/Los_Angeles","products":f["items"].as_array().unwrap().len(),"happyHourProfileId":"happy-hour","demoRecipes":PROVENANCE,"applied":false})
        );
        return Ok(());
    }
    if !(4..=5).contains(&args.len()) || !matches!(args[0].as_str(), "--verify" | "--apply") {
        return Err(invalid(
            "USAGE_NATIVE_EZZE_MODE_CONFIG_CREDENTIALS_STATE_OPTIONAL_REVIEWER",
        ));
    }
    let config = private_json(Path::new(&args[1]))?;
    let credentials = private_json(Path::new(&args[2]))?;
    let state_path = PathBuf::from(&args[3]);
    let root = std::env::current_dir()
        .map_err(|_| invalid("EZZE_REPOSITORY_REQUIRED"))?
        .join(".scratch/dev")
        .canonicalize()
        .map_err(|_| invalid("EZZE_REPOSITORY_REQUIRED"))?;
    let parent = state_path
        .parent()
        .ok_or_else(|| invalid("EZZE_PRIVATE_STATE_PATH_REQUIRED"))?
        .canonicalize()
        .map_err(|_| invalid("EZZE_PRIVATE_STATE_PATH_REQUIRED"))?;
    if !state_path.is_absolute()
        || !parent.starts_with(root)
        || fs::metadata(&parent)
            .map_err(|_| invalid("EZZE_PRIVATE_STATE_PATH_REQUIRED"))?
            .permissions()
            .mode()
            & 0o077
            != 0
    {
        return Err(invalid("EZZE_PRIVATE_STATE_PATH_REQUIRED"));
    }
    let lock_path = state_path.with_extension("lock");
    let mut lock = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&lock_path)
        .map_err(|_| invalid("EZZE_SEED_ALREADY_RUNNING"))?;
    writeln!(lock, "{}", std::process::id()).map_err(|_| invalid("EZZE_LOCK_UNAVAILABLE"))?;
    let _lock = SeedLock(lock_path);
    let digest = hex::encode(Sha256::digest(include_bytes!(
        "../../fixtures/pos/ezze-catalogue.json"
    )));
    let mut state = if state_path.exists() {
        serde_json::from_value::<SeedState>(private_json(&state_path)?)
            .map_err(|_| invalid("EZZE_STATE_INVALID"))?
    } else {
        SeedState {
            version: 1,
            company_id: COMPANY.into(),
            fixture_sha256: digest.clone(),
            commands: BTreeMap::new(),
        }
    };
    if state.version != 1 || state.company_id != COMPANY || state.fixture_sha256 != digest {
        return Err(invalid("EZZE_STATE_SOURCE_CHANGED"));
    }
    let session = SeedSession::login(&config, &credentials).await?;
    if args[0] == "--apply" {
        let reviewer = match args.get(4) {
            Some(path) => Some(SeedSession::login(&config, &private_json(Path::new(path))?).await?),
            None => None,
        };
        if reviewer
            .as_ref()
            .is_some_and(|r| r.user_id == session.user_id)
        {
            return Err(invalid("EZZE_INDEPENDENT_STOCK_REVIEWER_REQUIRED"));
        }
        let now = session.clock.now().get();
        let bootstrap = session
            .transaction(move |c, current| Box::pin(owner_bootstrap(c, current, now)))
            .await?;
        save_state(&state_path, &state)?;
        let register = seed_pos(&session, &mut state, &state_path, &bootstrap).await?;
        if bootstrap["settings"].is_null()
            || bootstrap["settings"]["accounting_approved_by"].is_null()
        {
            let reviewer = reviewer
                .as_ref()
                .ok_or_else(|| invalid("EZZE_INDEPENDENT_ACCOUNTING_REVIEWER_REQUIRED"))?;
            let settings = session
                .pos
                .catalogue_settings(HOST, session.proof.clone(), {
                    let s = session.selection.clone();
                    move || Ok(s)
                })
                .await
                .map_err(business)?
                .data;
            recorded_command(
                reviewer,
                &mut state,
                &state_path,
                "pos.accounting.approve",
                "accounting.approve",
                json!({"expectedVersion":settings.settings_version}),
            )
            .await?;
        }
        let stock = seed_stock(&session, reviewer.as_ref(), &mut state, &state_path).await?;
        println!(
            "{}",
            json!({"holding":"h004","company":COMPANY,"registerId":register,"normalAccountSignIn":true,"stockCount":stock,"commands":state.commands.len(),"applied":true})
        );
    }
    let catalogue = session
        .pos
        .catalogue_settings(HOST, session.proof.clone(), {
            let selection = session.selection.clone();
            move || Ok(selection)
        })
        .await
        .map_err(business)?
        .data;
    let products = &catalogue.products;
    let fixture = read_fixture()?;
    let menu: Vec<_> = products
        .iter()
        .filter(|p| {
            fixture["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["sku"] == p["sku"])
        })
        .collect();
    let recipe_count = menu
        .iter()
        .filter(|p| p["kind"] == "recipe" && p["recipe_json"].as_str().is_some_and(|x| x != "[]"))
        .count();
    let stock = session.stock().await?;
    let posted = if let Some(result) = state
        .commands
        .get("stock.initial.post")
        .and_then(|c| c.result.as_ref())
    {
        let id = text(
            &state.commands["stock.initial.create"]
                .result
                .clone()
                .ok_or_else(|| invalid("EZZE_STATE_INVALID"))?,
            "id",
        )?
        .to_owned();
        Some(
            session
                .verify_posted_count(id, text(result, "journalId")?.to_owned())
                .await?,
        )
    } else {
        None
    };
    println!("{}", json!({"stock":stock,"postedCount":posted}));
    println!(
        "{}",
        json!({"holding":"h004","company":COMPANY,"normalAccountSignIn":true,"menuProducts":menu.len(),"demoRecipes":recipe_count,"timezone":catalogue.timezone,"currency":catalogue.currency,"applied":args[0]=="--apply"})
    );
    Ok(())
}
#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("{}", e.code);
        std::process::exit(1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixture_and_keys_are_stable() {
        assert_eq!(
            read_fixture().unwrap()["items"].as_array().unwrap().len(),
            369
        );
        assert_eq!(key("rice"), key("rice"));
        assert_ne!(key("rice"), key("fish"));
        assert!(erpx_pos_server::public::commands::valid_uuid(&key("rice")));
    }
    #[test]
    fn development_database_guard_refuses_other_environments() {
        for raw in [
            "postgres://u:p@127.0.0.1:5432/erpx_stage_h004_write",
            "postgres://u:p@example.com:5432/erpx_dev_h004_write",
            "postgres://u:p@127.0.0.1:5435/erpx_dev_h004_write",
        ] {
            assert!(database(&json!({"url":raw}), "erpx_dev_h004_write").is_err());
        }
    }
}

#[cfg(test)]
mod catalogue_tests {
    use super::*;
    #[test]
    fn every_fixture_menu_adapts_to_the_actual_native_catalogue_contract() {
        let fixture = read_fixture().unwrap();
        for item in fixture["items"].as_array().unwrap() {
            let body = json!({"productId":format!("menu-{}",key(item["sku"].as_str().unwrap())),"barcode":"","category":item["category"],"kind":"recipe","station":"Kitchen","recipe":recipe(item),"modifiers":options(item,&fixture).unwrap(),"schedule":schedule(item),"taxInclusive":false,"enabled":true,"registerIds":["register"],"expectedVersion":0});
            assert!(
                PosCommand::parse(
                    PosOperation::CatalogSave,
                    CommandKey::new(key(item["sku"].as_str().unwrap())).unwrap(),
                    &body
                )
                .is_ok(),
                "{}",
                item["sku"]
            );
        }
    }
    #[test]
    fn demo_quantities_and_unresolved_policy_are_explicit() {
        let fixture = read_fixture().unwrap();
        let lunch = fixture["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["sku"] == "EZZE-LUNCH-SET-D")
            .unwrap();
        assert_eq!(schedule(lunch)["disabled"], true);
        let happy = fixture["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["availability"]["schedule"] == "happy-hour")
            .collect::<Vec<_>>();
        assert_eq!(happy.len(), 113);
        assert!(
            happy
                .iter()
                .all(|i| schedule(i)["profileId"] == "happy-hour")
        );
        let poke = fixture["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["sku"] == "EZZE-POKE-POKE-EZZE")
            .unwrap();
        let options = options(poke, &fixture).unwrap();
        assert_eq!(
            options["groups"][1]["choices"][1]["ingredients"][0]["productId"],
            ingredient_id("fish")
        );
        assert!(
            recipe(poke)
                .to_string()
                .contains("ezze-demo-ingredient-vegetables")
        );
        assert!(
            schedule(poke)["provenance"]
                .as_str()
                .unwrap()
                .contains("Demo recipe")
        );
    }
}
