//! Real Pg reads for the 13 cross-owner `hospitalitySetup` facts.
//!
//! Every source table lives in the same Holding Postgres database the PMS
//! pool serves (per-Holding pools in composition), and PMS adapters already
//! read sibling-owner tables directly (for example `pos_settings` in
//! `booking_postgres`). No fact needs a second pool or a cross-database
//! query, so all 13 are PMS-accessible here. Each statement mirrors the
//! owning crate's native registry literal byte for byte except `?` -> `$n`:
//! Organization `org_read_pms_hospitality_branches` /
//! `org_read_node_display_name`, Commerce
//! `commerce_rd_hospitality_setup_{commerce,products,stock}` +
//! `commerce_rd_warehouse_branch_active`, POS
//! `core_readpossettingsenabledcurrency_537` /
//! `core_readposrestaurantregisters_538` / `pos_core_tables`, Identity
//! `pc_pms_hospitality_roles`, Finance `finance_rd_open_period_ids` +
//! `finance_rd_pms_hospitality_active_{charts,accounts}` (the TS bridges in
//! the five `pms-hospitality-setup-facts.ts` adapters).
//!
//! The per-owner sub-port traits below are the exact contracts composition
//! may instead satisfy with the owner crates' own Pg readers; both bindings
//! execute identical SQL on the same Holding pool, so either is
//! parity-equivalent. `PgHospitalitySetupFacts::new(pool)` binds the Pg
//! sub-readers in this file. `UnavailableSetupFacts` (wave-2) stays the
//! fail-closed default until composition binds a composite.
use crate::application::hospitality_setup::{HospitalitySetupFacts, SetupFuture};
use crate::domain::hospitality_setup::{Row, configuration_unavailable, setup_facts_unavailable};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Map, Value};
use sqlx::{Column as _, Row as _};
use std::sync::Arc;

pub const SETUP_BRANCHES_SQL: &str = "SELECT id,display_name name FROM organization_nodes WHERE company_id=$1 AND kind='branch' AND status='active' AND ($2::text IS NULL OR id=$3) ORDER BY display_name";
pub const SETUP_COMPANY_NAME_SQL: &str = "SELECT display_name FROM organization_nodes WHERE id=$1";
pub const SETUP_COMMERCE_SQL: &str = "SELECT s.currency,s.chart_id,c.base_currency chart_currency,c.status chart_status FROM commerce_settings s LEFT JOIN (SELECT \"id\",\"company_id\",\"name\",\"base_currency\",\"accounting_basis\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM finance_charts) c ON c.id=s.chart_id AND c.company_id=s.company_id WHERE s.company_id=$1";
pub const SETUP_WAREHOUSES_SQL: &str = "SELECT id,name FROM commerce_warehouses WHERE company_id=$1 AND branch_id=$2 AND status='active'";
pub const SETUP_PRODUCTS_SQL: &str = "SELECT p.id,p.name,p.sku,p.unit,p.price_minor,p.tax_bps,p.version,c.kind,c.station,c.recipe_json,COALESCE(c.version,0) catalog_version FROM commerce_products p LEFT JOIN (SELECT \"product_id\",\"company_id\",\"barcode\",\"category\",\"kind\",\"station\",\"recipe_json\",\"modifiers_json\",\"tax_inclusive\",\"version\",\"enabled\",\"image_id\" FROM pos_catalog) c ON c.product_id=p.id WHERE p.company_id=$1 AND p.status='active' ORDER BY p.name";
pub const SETUP_STOCK_SQL: &str = "SELECT COUNT(*) n FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=$1 AND w.branch_id=$2 AND s.quantity_milli>0";
pub const SETUP_SETTINGS_SQL: &str =
    "SELECT enabled,currency FROM pos_settings WHERE company_id=$1";
pub const SETUP_REGISTERS_SQL: &str = "SELECT id,name,warehouse_id,mode FROM pos_registers WHERE company_id=$1 AND branch_id=$2 AND active=true AND mode='restaurant'";
pub const SETUP_TABLES_SQL: &str = "SELECT t.* FROM pos_tables t JOIN pos_registers r ON r.id=t.register_id WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) ORDER BY t.name";
pub const SETUP_ROLES_SQL: &str = "SELECT DISTINCT role,user_id FROM assignments WHERE company_id=$1 AND revoked_at IS NULL AND valid_from<=$2 AND valid_until>$3 AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=$4))";
pub const SETUP_PERIODS_SQL: &str = "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' AND start_date<=$2 AND end_date>=$3";
pub const SETUP_CHARTS_SQL: &str =
    "SELECT id,name,base_currency FROM finance_charts WHERE company_id=$1 AND status='active'";
pub const SETUP_ACCOUNTS_SQL: &str = "SELECT id,code,name,category,currency,chart_id FROM finance_accounts WHERE company_id=$1 AND status='active' ORDER BY code";

/// Organization facts (`pmsHospitalitySetupOrganizationFacts`).
pub trait HospitalityOrganizationFacts: Send + Sync {
    fn branches<'a>(
        &'a self,
        company: &'a str,
        branch: Option<&'a str>,
        branch2: Option<&'a str>,
    ) -> SetupFuture<'a, Vec<Row>>;
    fn company_name<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Option<Row>>;
}

/// Commerce facts (`pmsHospitalitySetupCommerceFacts`).
pub trait HospitalityCommerceFacts: Send + Sync {
    fn commerce<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Option<Row>>;
    fn warehouses<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Vec<Row>>;
    fn products<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Vec<Row>>;
    fn stock<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Option<Row>>;
}

/// POS facts (`pmsHospitalitySetupPosFacts`).
pub trait HospitalityPosFacts: Send + Sync {
    fn settings<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Option<Row>>;
    fn registers<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Vec<Row>>;
    fn tables<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Vec<Row>>;
}

/// Identity-access facts (`pmsHospitalitySetupIdentityAccessFacts`).
pub trait HospitalityIdentityFacts: Send + Sync {
    fn roles<'a>(
        &'a self,
        company: &'a str,
        now1: i64,
        now2: i64,
        branch: &'a str,
    ) -> SetupFuture<'a, Vec<Row>>;
}

/// Finance facts (`pmsHospitalitySetupFinanceFacts`).
pub trait HospitalityFinanceFacts: Send + Sync {
    fn periods<'a>(
        &'a self,
        company: &'a str,
        date: &'a str,
        date2: &'a str,
    ) -> SetupFuture<'a, Vec<Row>>;
    fn charts<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Vec<Row>>;
    fn accounts<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Vec<Row>>;
}

/// `en-CA` date in `Asia/Bangkok` for `now_ms` (TS `Intl` fallback when no
/// hotel snapshot). Reuses the room-board UTC+7 civil-date conversion; no
/// timezone database is needed for the fixed +07:00 offset.
pub fn today_bangkok(now_ms: i64) -> String {
    crate::domain::room_board::default_date(now_ms)
}

fn cell(
    row: &sqlx::postgres::PgRow,
    index: usize,
) -> Result<Value, PgTransactionError<BusinessError>> {
    let unavailable = PgTransactionError::Business(configuration_unavailable());
    if let Ok(value) = row.try_get::<Option<Value>, usize>(index) {
        return Ok(value.unwrap_or(Value::Null));
    }
    if let Ok(value) = row.try_get::<Option<bool>, usize>(index) {
        return Ok(value.map_or(Value::Null, Value::Bool));
    }
    if let Ok(value) = row.try_get::<Option<i64>, usize>(index) {
        return Ok(value.map_or(Value::Null, Value::from));
    }
    if let Ok(value) = row.try_get::<Option<f64>, usize>(index) {
        return Ok(value
            .and_then(serde_json::Number::from_f64)
            .map_or(Value::Null, Value::Number));
    }
    if let Ok(value) = row.try_get::<Option<String>, usize>(index) {
        return Ok(value.map_or(Value::Null, Value::String));
    }
    Err(unavailable)
}

fn to_row(row: &sqlx::postgres::PgRow) -> Result<Row, PgTransactionError<BusinessError>> {
    let mut map = Map::with_capacity(row.columns().len());
    for (index, column) in row.columns().iter().enumerate() {
        map.insert(column.name().to_owned(), cell(row, index)?);
    }
    Ok(map)
}

fn finish<T>(result: Result<T, PgTransactionError<BusinessError>>) -> Result<T, BusinessError> {
    result.map_err(|error| match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => configuration_unavailable(),
    })
}

pub struct PgHospitalityOrganizationFacts {
    pool: DatabasePool,
}

impl PgHospitalityOrganizationFacts {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl HospitalityOrganizationFacts for PgHospitalityOrganizationFacts {
    fn branches<'a>(
        &'a self,
        company: &'a str,
        branch: Option<&'a str>,
        branch2: Option<&'a str>,
    ) -> SetupFuture<'a, Vec<Row>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let branch = branch.map(str::to_owned);
        let branch2 = branch2.map(str::to_owned);
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let branch = branch.clone();
                    let branch2 = branch2.clone();
                    Box::pin(async move {
                        let rows = sqlx::query(SETUP_BRANCHES_SQL)
                            .bind(company.as_str())
                            .bind(branch.as_deref())
                            .bind(branch2.as_deref())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        rows.iter().map(to_row).collect()
                    })
                })
                .await,
            )
        })
    }

    fn company_name<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Option<Row>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    Box::pin(async move {
                        let row = sqlx::query(SETUP_COMPANY_NAME_SQL)
                            .bind(company.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        row.as_ref().map(to_row).transpose()
                    })
                })
                .await,
            )
        })
    }
}

enum CommerceSource {
    Legacy(DatabasePool),
    Owner(Arc<dyn HospitalityCommerceFacts>),
}

pub struct PgHospitalityCommerceFacts {
    source: CommerceSource,
}

impl PgHospitalityCommerceFacts {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            source: CommerceSource::Legacy(pool),
        }
    }

    pub fn split(owner: Arc<dyn HospitalityCommerceFacts>) -> Self {
        Self {
            source: CommerceSource::Owner(owner),
        }
    }
}

impl HospitalityCommerceFacts for PgHospitalityCommerceFacts {
    fn commerce<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Option<Row>> {
        if let CommerceSource::Owner(owner) = &self.source {
            return owner.commerce(company);
        }
        let pool = match &self.source {
            CommerceSource::Legacy(pool) => pool.clone(),
            CommerceSource::Owner(_) => {
                return Box::pin(async move { Err(setup_facts_unavailable()) });
            }
        };
        let unit = PgUnitOfWork::new(pool);
        let company = company.to_owned();
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    Box::pin(async move {
                        let row = sqlx::query(SETUP_COMMERCE_SQL)
                            .bind(company.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        row.as_ref().map(to_row).transpose()
                    })
                })
                .await,
            )
        })
    }

    fn warehouses<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Vec<Row>> {
        if let CommerceSource::Owner(owner) = &self.source {
            return owner.warehouses(company, branch);
        }
        let pool = match &self.source {
            CommerceSource::Legacy(pool) => pool.clone(),
            CommerceSource::Owner(_) => {
                return Box::pin(async move { Err(setup_facts_unavailable()) });
            }
        };
        let unit = PgUnitOfWork::new(pool);
        let company = company.to_owned();
        let branch = branch.to_owned();
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let branch = branch.clone();
                    Box::pin(async move {
                        let rows = sqlx::query(SETUP_WAREHOUSES_SQL)
                            .bind(company.as_str())
                            .bind(branch.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        rows.iter().map(to_row).collect()
                    })
                })
                .await,
            )
        })
    }

    fn products<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Vec<Row>> {
        if let CommerceSource::Owner(owner) = &self.source {
            return owner.products(company);
        }
        let pool = match &self.source {
            CommerceSource::Legacy(pool) => pool.clone(),
            CommerceSource::Owner(_) => {
                return Box::pin(async move { Err(setup_facts_unavailable()) });
            }
        };
        let unit = PgUnitOfWork::new(pool);
        let company = company.to_owned();
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    Box::pin(async move {
                        let rows = sqlx::query(SETUP_PRODUCTS_SQL)
                            .bind(company.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        rows.iter().map(to_row).collect()
                    })
                })
                .await,
            )
        })
    }

    fn stock<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Option<Row>> {
        if let CommerceSource::Owner(owner) = &self.source {
            return owner.stock(company, branch);
        }
        let pool = match &self.source {
            CommerceSource::Legacy(pool) => pool.clone(),
            CommerceSource::Owner(_) => {
                return Box::pin(async move { Err(setup_facts_unavailable()) });
            }
        };
        let unit = PgUnitOfWork::new(pool);
        let company = company.to_owned();
        let branch = branch.to_owned();
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let branch = branch.clone();
                    Box::pin(async move {
                        let row = sqlx::query(SETUP_STOCK_SQL)
                            .bind(company.as_str())
                            .bind(branch.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        row.as_ref().map(to_row).transpose()
                    })
                })
                .await,
            )
        })
    }
}

enum PosSource {
    Legacy(DatabasePool),
    Owner(Arc<dyn HospitalityPosFacts>),
}

pub struct PgHospitalityPosFacts {
    source: PosSource,
}

impl PgHospitalityPosFacts {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            source: PosSource::Legacy(pool),
        }
    }

    pub fn split(owner: Arc<dyn HospitalityPosFacts>) -> Self {
        Self {
            source: PosSource::Owner(owner),
        }
    }
}

impl HospitalityPosFacts for PgHospitalityPosFacts {
    fn settings<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Option<Row>> {
        if let PosSource::Owner(owner) = &self.source {
            return owner.settings(company);
        }
        let pool = match &self.source {
            PosSource::Legacy(pool) => pool.clone(),
            PosSource::Owner(_) => {
                return Box::pin(async move { Err(setup_facts_unavailable()) });
            }
        };
        let unit = PgUnitOfWork::new(pool);
        let company = company.to_owned();
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    Box::pin(async move {
                        let row = sqlx::query(SETUP_SETTINGS_SQL)
                            .bind(company.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        row.as_ref().map(to_row).transpose()
                    })
                })
                .await,
            )
        })
    }

    fn registers<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Vec<Row>> {
        if let PosSource::Owner(owner) = &self.source {
            return owner.registers(company, branch);
        }
        let pool = match &self.source {
            PosSource::Legacy(pool) => pool.clone(),
            PosSource::Owner(_) => {
                return Box::pin(async move { Err(setup_facts_unavailable()) });
            }
        };
        let unit = PgUnitOfWork::new(pool);
        let company = company.to_owned();
        let branch = branch.to_owned();
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let branch = branch.clone();
                    Box::pin(async move {
                        let rows = sqlx::query(SETUP_REGISTERS_SQL)
                            .bind(company.as_str())
                            .bind(branch.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        rows.iter().map(to_row).collect()
                    })
                })
                .await,
            )
        })
    }

    fn tables<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Vec<Row>> {
        if let PosSource::Owner(owner) = &self.source {
            return owner.tables(company, branch);
        }
        let pool = match &self.source {
            PosSource::Legacy(pool) => pool.clone(),
            PosSource::Owner(_) => {
                return Box::pin(async move { Err(setup_facts_unavailable()) });
            }
        };
        let unit = PgUnitOfWork::new(pool);
        let company = company.to_owned();
        let branch = branch.to_owned();
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let branch = branch.clone();
                    Box::pin(async move {
                        let rows = sqlx::query(SETUP_TABLES_SQL)
                            .bind(company.as_str())
                            .bind(branch.as_str())
                            .bind(branch.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        rows.iter().map(to_row).collect()
                    })
                })
                .await,
            )
        })
    }
}

pub struct PgHospitalityIdentityFacts {
    pool: DatabasePool,
}

impl PgHospitalityIdentityFacts {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl HospitalityIdentityFacts for PgHospitalityIdentityFacts {
    fn roles<'a>(
        &'a self,
        company: &'a str,
        now1: i64,
        now2: i64,
        branch: &'a str,
    ) -> SetupFuture<'a, Vec<Row>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let branch = branch.to_owned();
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let branch = branch.clone();
                    Box::pin(async move {
                        let rows = sqlx::query(SETUP_ROLES_SQL)
                            .bind(company.as_str())
                            .bind(now1)
                            .bind(now2)
                            .bind(branch.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        rows.iter().map(to_row).collect()
                    })
                })
                .await,
            )
        })
    }
}

enum FinanceSource {
    Legacy(DatabasePool),
    Owner(Arc<dyn HospitalityFinanceFacts>),
}

pub struct PgHospitalityFinanceFacts {
    source: FinanceSource,
}

impl PgHospitalityFinanceFacts {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            source: FinanceSource::Legacy(pool),
        }
    }

    pub fn split(owner: Arc<dyn HospitalityFinanceFacts>) -> Self {
        Self {
            source: FinanceSource::Owner(owner),
        }
    }
}

impl HospitalityFinanceFacts for PgHospitalityFinanceFacts {
    fn periods<'a>(
        &'a self,
        company: &'a str,
        date: &'a str,
        date2: &'a str,
    ) -> SetupFuture<'a, Vec<Row>> {
        if let FinanceSource::Owner(owner) = &self.source {
            return owner.periods(company, date, date2);
        }
        let pool = match &self.source {
            FinanceSource::Legacy(pool) => pool.clone(),
            FinanceSource::Owner(_) => {
                return Box::pin(async move { Err(setup_facts_unavailable()) });
            }
        };
        let unit = PgUnitOfWork::new(pool);
        let company = company.to_owned();
        let date = date.to_owned();
        let date2 = date2.to_owned();
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let date = date.clone();
                    let date2 = date2.clone();
                    Box::pin(async move {
                        let rows = sqlx::query(SETUP_PERIODS_SQL)
                            .bind(company.as_str())
                            .bind(date.as_str())
                            .bind(date2.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        rows.iter().map(to_row).collect()
                    })
                })
                .await,
            )
        })
    }

    fn charts<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Vec<Row>> {
        if let FinanceSource::Owner(owner) = &self.source {
            return owner.charts(company);
        }
        let pool = match &self.source {
            FinanceSource::Legacy(pool) => pool.clone(),
            FinanceSource::Owner(_) => {
                return Box::pin(async move { Err(setup_facts_unavailable()) });
            }
        };
        let unit = PgUnitOfWork::new(pool);
        let company = company.to_owned();
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    Box::pin(async move {
                        let rows = sqlx::query(SETUP_CHARTS_SQL)
                            .bind(company.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        rows.iter().map(to_row).collect()
                    })
                })
                .await,
            )
        })
    }

    fn accounts<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Vec<Row>> {
        if let FinanceSource::Owner(owner) = &self.source {
            return owner.accounts(company);
        }
        let pool = match &self.source {
            FinanceSource::Legacy(pool) => pool.clone(),
            FinanceSource::Owner(_) => {
                return Box::pin(async move { Err(setup_facts_unavailable()) });
            }
        };
        let unit = PgUnitOfWork::new(pool);
        let company = company.to_owned();
        Box::pin(async move {
            finish(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    Box::pin(async move {
                        let rows = sqlx::query(SETUP_ACCOUNTS_SQL)
                            .bind(company.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| configuration_unavailable())?;
                        rows.iter().map(to_row).collect()
                    })
                })
                .await,
            )
        })
    }
}

pub struct UnavailableHospitalityCommerceFacts;

impl HospitalityCommerceFacts for UnavailableHospitalityCommerceFacts {
    fn commerce<'a>(&'a self, _company: &'a str) -> SetupFuture<'a, Option<Row>> {
        Box::pin(async move { Err(setup_facts_unavailable()) })
    }

    fn warehouses<'a>(&'a self, _company: &'a str, _branch: &'a str) -> SetupFuture<'a, Vec<Row>> {
        Box::pin(async move { Err(setup_facts_unavailable()) })
    }

    fn products<'a>(&'a self, _company: &'a str) -> SetupFuture<'a, Vec<Row>> {
        Box::pin(async move { Err(setup_facts_unavailable()) })
    }

    fn stock<'a>(&'a self, _company: &'a str, _branch: &'a str) -> SetupFuture<'a, Option<Row>> {
        Box::pin(async move { Err(setup_facts_unavailable()) })
    }
}

pub struct UnavailableHospitalityPosFacts;

impl HospitalityPosFacts for UnavailableHospitalityPosFacts {
    fn settings<'a>(&'a self, _company: &'a str) -> SetupFuture<'a, Option<Row>> {
        Box::pin(async move { Err(setup_facts_unavailable()) })
    }

    fn registers<'a>(&'a self, _company: &'a str, _branch: &'a str) -> SetupFuture<'a, Vec<Row>> {
        Box::pin(async move { Err(setup_facts_unavailable()) })
    }

    fn tables<'a>(&'a self, _company: &'a str, _branch: &'a str) -> SetupFuture<'a, Vec<Row>> {
        Box::pin(async move { Err(setup_facts_unavailable()) })
    }
}

pub struct UnavailableHospitalityFinanceFacts;

impl HospitalityFinanceFacts for UnavailableHospitalityFinanceFacts {
    fn periods<'a>(
        &'a self,
        _company: &'a str,
        _date: &'a str,
        _date2: &'a str,
    ) -> SetupFuture<'a, Vec<Row>> {
        Box::pin(async move { Err(setup_facts_unavailable()) })
    }

    fn charts<'a>(&'a self, _company: &'a str) -> SetupFuture<'a, Vec<Row>> {
        Box::pin(async move { Err(setup_facts_unavailable()) })
    }

    fn accounts<'a>(&'a self, _company: &'a str) -> SetupFuture<'a, Vec<Row>> {
        Box::pin(async move { Err(setup_facts_unavailable()) })
    }
}

/// Composite `HospitalitySetupFacts` delegating to the five per-owner
/// sub-ports. Composition may inject owner-crate readers per sub-port;
/// `new` binds the Pg sub-readers above on one Holding pool.
pub struct PgHospitalitySetupFacts {
    organization: Arc<dyn HospitalityOrganizationFacts>,
    commerce: Arc<dyn HospitalityCommerceFacts>,
    pos: Arc<dyn HospitalityPosFacts>,
    identity: Arc<dyn HospitalityIdentityFacts>,
    finance: Arc<dyn HospitalityFinanceFacts>,
}

impl PgHospitalitySetupFacts {
    pub fn new(pool: DatabasePool) -> Self {
        Self::from_ports(
            Arc::new(PgHospitalityOrganizationFacts::new(pool.clone())),
            Arc::new(PgHospitalityCommerceFacts::new(pool.clone())),
            Arc::new(PgHospitalityPosFacts::new(pool.clone())),
            Arc::new(PgHospitalityIdentityFacts::new(pool.clone())),
            Arc::new(PgHospitalityFinanceFacts::new(pool)),
        )
    }

    pub fn legacy(pool: DatabasePool) -> Self {
        Self::new(pool)
    }

    pub fn split(
        organization: Arc<dyn HospitalityOrganizationFacts>,
        commerce: PgHospitalityCommerceFacts,
        pos: PgHospitalityPosFacts,
        identity: Arc<dyn HospitalityIdentityFacts>,
        finance: PgHospitalityFinanceFacts,
    ) -> Self {
        Self::from_ports(
            organization,
            Arc::new(commerce),
            Arc::new(pos),
            identity,
            Arc::new(finance),
        )
    }

    pub fn from_ports(
        organization: Arc<dyn HospitalityOrganizationFacts>,
        commerce: Arc<dyn HospitalityCommerceFacts>,
        pos: Arc<dyn HospitalityPosFacts>,
        identity: Arc<dyn HospitalityIdentityFacts>,
        finance: Arc<dyn HospitalityFinanceFacts>,
    ) -> Self {
        Self {
            organization,
            commerce,
            pos,
            identity,
            finance,
        }
    }
}

impl HospitalitySetupFacts for PgHospitalitySetupFacts {
    fn branches<'a>(
        &'a self,
        company: &'a str,
        branch: Option<&'a str>,
        branch2: Option<&'a str>,
    ) -> SetupFuture<'a, Vec<Row>> {
        self.organization.branches(company, branch, branch2)
    }
    fn commerce<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Option<Row>> {
        self.commerce.commerce(company)
    }
    fn settings<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Option<Row>> {
        self.pos.settings(company)
    }
    fn warehouses<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Vec<Row>> {
        self.commerce.warehouses(company, branch)
    }
    fn registers<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Vec<Row>> {
        self.pos.registers(company, branch)
    }
    fn roles<'a>(
        &'a self,
        company: &'a str,
        now1: i64,
        now2: i64,
        branch: &'a str,
    ) -> SetupFuture<'a, Vec<Row>> {
        self.identity.roles(company, now1, now2, branch)
    }
    fn periods<'a>(
        &'a self,
        company: &'a str,
        date: &'a str,
        date2: &'a str,
    ) -> SetupFuture<'a, Vec<Row>> {
        self.finance.periods(company, date, date2)
    }
    fn charts<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Vec<Row>> {
        self.finance.charts(company)
    }
    fn accounts<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Vec<Row>> {
        self.finance.accounts(company)
    }
    fn products<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Vec<Row>> {
        self.commerce.products(company)
    }
    fn tables<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Vec<Row>> {
        self.pos.tables(company, branch)
    }
    fn stock<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Option<Row>> {
        self.commerce.stock(company, branch)
    }
    fn company_name<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Option<Row>> {
        self.organization.company_name(company)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn marks(sql: &str) -> Vec<&str> {
        let mut out = Vec::new();
        let mut rest = sql;
        while let Some(at) = rest.find('$') {
            let tail = &rest[at + 1..];
            let digits: usize = tail.bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits > 0 {
                out.push(&tail[..digits]);
            }
            rest = &tail[digits..];
        }
        out
    }

    #[test]
    fn sql_literals_match_owner_registries() {
        assert_eq!(
            SETUP_BRANCHES_SQL,
            "SELECT id,display_name name FROM organization_nodes WHERE company_id=$1 AND kind='branch' AND status='active' AND ($2::text IS NULL OR id=$3) ORDER BY display_name"
        );
        assert_eq!(
            SETUP_COMPANY_NAME_SQL,
            "SELECT display_name FROM organization_nodes WHERE id=$1"
        );
        assert_eq!(
            SETUP_COMMERCE_SQL,
            "SELECT s.currency,s.chart_id,c.base_currency chart_currency,c.status chart_status FROM commerce_settings s LEFT JOIN (SELECT \"id\",\"company_id\",\"name\",\"base_currency\",\"accounting_basis\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM finance_charts) c ON c.id=s.chart_id AND c.company_id=s.company_id WHERE s.company_id=$1"
        );
        assert_eq!(
            SETUP_WAREHOUSES_SQL,
            "SELECT id,name FROM commerce_warehouses WHERE company_id=$1 AND branch_id=$2 AND status='active'"
        );
        assert_eq!(
            SETUP_PRODUCTS_SQL,
            "SELECT p.id,p.name,p.sku,p.unit,p.price_minor,p.tax_bps,p.version,c.kind,c.station,c.recipe_json,COALESCE(c.version,0) catalog_version FROM commerce_products p LEFT JOIN (SELECT \"product_id\",\"company_id\",\"barcode\",\"category\",\"kind\",\"station\",\"recipe_json\",\"modifiers_json\",\"tax_inclusive\",\"version\",\"enabled\",\"image_id\" FROM pos_catalog) c ON c.product_id=p.id WHERE p.company_id=$1 AND p.status='active' ORDER BY p.name"
        );
        assert_eq!(
            SETUP_STOCK_SQL,
            "SELECT COUNT(*) n FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=$1 AND w.branch_id=$2 AND s.quantity_milli>0"
        );
        assert_eq!(
            SETUP_SETTINGS_SQL,
            "SELECT enabled,currency FROM pos_settings WHERE company_id=$1"
        );
        assert_eq!(
            SETUP_REGISTERS_SQL,
            "SELECT id,name,warehouse_id,mode FROM pos_registers WHERE company_id=$1 AND branch_id=$2 AND active=true AND mode='restaurant'"
        );
        assert_eq!(
            SETUP_TABLES_SQL,
            "SELECT t.* FROM pos_tables t JOIN pos_registers r ON r.id=t.register_id WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) ORDER BY t.name"
        );
        assert_eq!(
            SETUP_ROLES_SQL,
            "SELECT DISTINCT role,user_id FROM assignments WHERE company_id=$1 AND revoked_at IS NULL AND valid_from<=$2 AND valid_until>$3 AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=$4))"
        );
        assert_eq!(
            SETUP_PERIODS_SQL,
            "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' AND start_date<=$2 AND end_date>=$3"
        );
        assert_eq!(
            SETUP_CHARTS_SQL,
            "SELECT id,name,base_currency FROM finance_charts WHERE company_id=$1 AND status='active'"
        );
        assert_eq!(
            SETUP_ACCOUNTS_SQL,
            "SELECT id,code,name,category,currency,chart_id FROM finance_accounts WHERE company_id=$1 AND status='active' ORDER BY code"
        );
        for sql in [
            SETUP_BRANCHES_SQL,
            SETUP_COMPANY_NAME_SQL,
            SETUP_COMMERCE_SQL,
            SETUP_WAREHOUSES_SQL,
            SETUP_PRODUCTS_SQL,
            SETUP_STOCK_SQL,
            SETUP_SETTINGS_SQL,
            SETUP_REGISTERS_SQL,
            SETUP_TABLES_SQL,
            SETUP_ROLES_SQL,
            SETUP_PERIODS_SQL,
            SETUP_CHARTS_SQL,
            SETUP_ACCOUNTS_SQL,
        ] {
            assert!(sql.starts_with("SELECT "), "facts must stay SELECT-only");
            assert!(!sql.contains(';'), "facts must stay single statements");
        }
    }

    #[test]
    fn sql_binds_match_ts_arity() {
        assert_eq!(marks(SETUP_BRANCHES_SQL), ["1", "2", "3"]);
        assert_eq!(marks(SETUP_COMPANY_NAME_SQL), ["1"]);
        assert_eq!(marks(SETUP_COMMERCE_SQL), ["1"]);
        assert_eq!(marks(SETUP_WAREHOUSES_SQL), ["1", "2"]);
        assert_eq!(marks(SETUP_PRODUCTS_SQL), ["1"]);
        assert_eq!(marks(SETUP_STOCK_SQL), ["1", "2"]);
        assert_eq!(marks(SETUP_SETTINGS_SQL), ["1"]);
        assert_eq!(marks(SETUP_REGISTERS_SQL), ["1", "2"]);
        assert_eq!(marks(SETUP_TABLES_SQL), ["1", "2", "3"]);
        assert_eq!(marks(SETUP_ROLES_SQL), ["1", "2", "3", "4"]);
        assert_eq!(marks(SETUP_PERIODS_SQL), ["1", "2", "3"]);
        assert_eq!(marks(SETUP_CHARTS_SQL), ["1"]);
        assert_eq!(marks(SETUP_ACCOUNTS_SQL), ["1"]);
    }

    #[test]
    fn bangkok_date_uses_fixed_plus_seven() {
        // Unix epoch is 1970-01-01 07:00 in Bangkok; one millisecond before
        // local midnight still belongs to the previous civil date.
        assert_eq!(today_bangkok(0), "1970-01-01");
        assert_eq!(today_bangkok(-25_200_000), "1970-01-01");
        assert_eq!(today_bangkok(-25_200_001), "1969-12-31");
    }

    struct StubOrg(Arc<Mutex<Vec<&'static str>>>);
    struct StubCommerce(Arc<Mutex<Vec<&'static str>>>);
    struct StubPos(Arc<Mutex<Vec<&'static str>>>);
    struct StubIdentity(Arc<Mutex<Vec<&'static str>>>);
    struct StubFinance(Arc<Mutex<Vec<&'static str>>>);

    fn hit(log: &Arc<Mutex<Vec<&'static str>>>, name: &'static str) {
        log.lock().unwrap().push(name);
    }

    impl HospitalityOrganizationFacts for StubOrg {
        fn branches<'a>(
            &'a self,
            _c: &'a str,
            _b: Option<&'a str>,
            _b2: Option<&'a str>,
        ) -> SetupFuture<'a, Vec<Row>> {
            hit(&self.0, "branches");
            Box::pin(async move { Ok(vec![Map::new()]) })
        }
        fn company_name<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Option<Row>> {
            hit(&self.0, "company_name");
            Box::pin(async move { Ok(Some(Map::new())) })
        }
    }

    impl HospitalityCommerceFacts for StubCommerce {
        fn commerce<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Option<Row>> {
            hit(&self.0, "commerce");
            Box::pin(async move { Ok(None) })
        }
        fn warehouses<'a>(&'a self, _c: &'a str, _b: &'a str) -> SetupFuture<'a, Vec<Row>> {
            hit(&self.0, "warehouses");
            Box::pin(async move { Ok(vec![]) })
        }
        fn products<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Vec<Row>> {
            hit(&self.0, "products");
            Box::pin(async move { Ok(vec![]) })
        }
        fn stock<'a>(&'a self, _c: &'a str, _b: &'a str) -> SetupFuture<'a, Option<Row>> {
            hit(&self.0, "stock");
            Box::pin(async move { Ok(None) })
        }
    }

    impl HospitalityPosFacts for StubPos {
        fn settings<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Option<Row>> {
            hit(&self.0, "settings");
            Box::pin(async move { Ok(None) })
        }
        fn registers<'a>(&'a self, _c: &'a str, _b: &'a str) -> SetupFuture<'a, Vec<Row>> {
            hit(&self.0, "registers");
            Box::pin(async move { Ok(vec![]) })
        }
        fn tables<'a>(&'a self, _c: &'a str, _b: &'a str) -> SetupFuture<'a, Vec<Row>> {
            hit(&self.0, "tables");
            Box::pin(async move { Ok(vec![]) })
        }
    }

    impl HospitalityIdentityFacts for StubIdentity {
        fn roles<'a>(
            &'a self,
            _c: &'a str,
            _n1: i64,
            _n2: i64,
            _b: &'a str,
        ) -> SetupFuture<'a, Vec<Row>> {
            hit(&self.0, "roles");
            Box::pin(async move { Ok(vec![]) })
        }
    }

    impl HospitalityFinanceFacts for StubFinance {
        fn periods<'a>(
            &'a self,
            _c: &'a str,
            _d: &'a str,
            _d2: &'a str,
        ) -> SetupFuture<'a, Vec<Row>> {
            hit(&self.0, "periods");
            Box::pin(async move { Ok(vec![]) })
        }
        fn charts<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Vec<Row>> {
            hit(&self.0, "charts");
            Box::pin(async move { Ok(vec![]) })
        }
        fn accounts<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Vec<Row>> {
            hit(&self.0, "accounts");
            Box::pin(async move { Ok(vec![]) })
        }
    }

    #[tokio::test]
    async fn composite_delegates_every_fact() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let facts = PgHospitalitySetupFacts::from_ports(
            Arc::new(StubOrg(log.clone())),
            Arc::new(StubCommerce(log.clone())),
            Arc::new(StubPos(log.clone())),
            Arc::new(StubIdentity(log.clone())),
            Arc::new(StubFinance(log.clone())),
        );
        facts.branches("c", None, None).await.unwrap();
        facts.commerce("c").await.unwrap();
        facts.settings("c").await.unwrap();
        facts.warehouses("c", "b").await.unwrap();
        facts.registers("c", "b").await.unwrap();
        facts.roles("c", 1, 2, "b").await.unwrap();
        facts
            .periods("c", "2026-11-28", "2026-11-28")
            .await
            .unwrap();
        facts.charts("c").await.unwrap();
        facts.accounts("c").await.unwrap();
        facts.products("c").await.unwrap();
        facts.tables("c", "b").await.unwrap();
        facts.stock("c", "b").await.unwrap();
        facts.company_name("c").await.unwrap();
        assert_eq!(
            *log.lock().unwrap(),
            vec![
                "branches",
                "commerce",
                "settings",
                "warehouses",
                "registers",
                "roles",
                "periods",
                "charts",
                "accounts",
                "products",
                "tables",
                "stock",
                "company_name",
            ]
        );
    }

    struct MarkerFinance;

    impl HospitalityFinanceFacts for MarkerFinance {
        fn periods<'a>(
            &'a self,
            _c: &'a str,
            _d: &'a str,
            _d2: &'a str,
        ) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move {
                let mut row = Row::new();
                row.insert("id".into(), Value::String("owner-period".into()));
                Ok(vec![row])
            })
        }
        fn charts<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move {
                let mut row = Row::new();
                row.insert("id".into(), Value::String("owner-chart".into()));
                Ok(vec![row])
            })
        }
        fn accounts<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move {
                let mut row = Row::new();
                row.insert("id".into(), Value::String("owner-account".into()));
                Ok(vec![row])
            })
        }
    }

    #[tokio::test]
    async fn split_finance_delegates_to_owner_port() {
        let facts = PgHospitalityFinanceFacts::split(Arc::new(MarkerFinance));
        let periods = facts.periods("c", "2026-11-28", "2026-11-28").await.unwrap();
        assert_eq!(
            periods[0].get("id"),
            Some(&Value::String("owner-period".into()))
        );
        let charts = facts.charts("c").await.unwrap();
        assert_eq!(
            charts[0].get("id"),
            Some(&Value::String("owner-chart".into()))
        );
        let accounts = facts.accounts("c").await.unwrap();
        assert_eq!(
            accounts[0].get("id"),
            Some(&Value::String("owner-account".into()))
        );
    }

    #[tokio::test]
    async fn unavailable_split_ports_fail_closed() {
        let finance = UnavailableHospitalityFinanceFacts;
        assert_eq!(
            finance
                .periods("c", "2026-11-28", "2026-11-28")
                .await
                .unwrap_err()
                .code,
            "PMS_SETUP_FACTS_UNAVAILABLE"
        );
        assert_eq!(
            finance.charts("c").await.unwrap_err().code,
            "PMS_SETUP_FACTS_UNAVAILABLE"
        );
        assert_eq!(
            finance.accounts("c").await.unwrap_err().code,
            "PMS_SETUP_FACTS_UNAVAILABLE"
        );
        let pos = UnavailableHospitalityPosFacts;
        assert_eq!(
            pos.settings("c").await.unwrap_err().code,
            "PMS_SETUP_FACTS_UNAVAILABLE"
        );
        assert_eq!(
            pos.registers("c", "b").await.unwrap_err().code,
            "PMS_SETUP_FACTS_UNAVAILABLE"
        );
        assert_eq!(
            pos.tables("c", "b").await.unwrap_err().code,
            "PMS_SETUP_FACTS_UNAVAILABLE"
        );
        let commerce = UnavailableHospitalityCommerceFacts;
        assert_eq!(
            commerce.commerce("c").await.unwrap_err().code,
            "PMS_SETUP_FACTS_UNAVAILABLE"
        );
        assert_eq!(
            commerce.products("c").await.unwrap_err().code,
            "PMS_SETUP_FACTS_UNAVAILABLE"
        );
        assert_eq!(
            commerce.warehouses("c", "b").await.unwrap_err().code,
            "PMS_SETUP_FACTS_UNAVAILABLE"
        );
        assert_eq!(
            commerce.stock("c", "b").await.unwrap_err().code,
            "PMS_SETUP_FACTS_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn split_composite_delegates_in_scope_facts_to_owners() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let facts = PgHospitalitySetupFacts::split(
            Arc::new(StubOrg(log.clone())),
            PgHospitalityCommerceFacts::split(Arc::new(StubCommerce(log.clone()))),
            PgHospitalityPosFacts::split(Arc::new(StubPos(log.clone()))),
            Arc::new(StubIdentity(log.clone())),
            PgHospitalityFinanceFacts::split(Arc::new(StubFinance(log.clone()))),
        );
        facts.charts("c").await.unwrap();
        facts.accounts("c").await.unwrap();
        facts
            .periods("c", "2026-11-28", "2026-11-28")
            .await
            .unwrap();
        facts.registers("c", "b").await.unwrap();
        facts.tables("c", "b").await.unwrap();
        facts.commerce("c").await.unwrap();
        facts.products("c").await.unwrap();
        assert_eq!(
            *log.lock().unwrap(),
            vec![
                "charts",
                "accounts",
                "periods",
                "registers",
                "tables",
                "commerce",
                "products",
            ]
        );
    }
}
