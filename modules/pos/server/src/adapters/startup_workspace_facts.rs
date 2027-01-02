//! Concrete PostgreSQL facts backend for the POS startup workspace.
//!
//! Owner-local successor of the retained TypeScript fact reads behind
//! `posStartupWorkspace` (`modules/pos/server/src/adapters/startup.ts`):
//! master choices (Commerce warehouses/products + posting mapping),
//! Organization starter nodes, the conditional Finance master source and
//! the conditional bootstrap Finance references. Settings + registers
//! already exist as `PgStartupFactsRead` (`SETTINGS_SQL` / `REGISTERS_SQL`
//! in `native_r3_l10_startup_facts`); this module reuses those literals on
//! the caller's unit (census W6a) so every read shares one snapshot.
//!
//! Every statement below is the `$n` twin of its owner-registered literal:
//! `commerce_rd_pos_startup_warehouses`, `commerce_rd_pos_startup_products`
//! and `commerce_rd_posting_mapping_state` (Commerce read registry),
//! `finance_starter_organization_nodes` (Organization owner write
//! registry), `finance_rd_commerce_settings_image` with its
//! `finance_rd_commerce_sales_defaults` fallback and
//! `finance_rd_money_settings_image` (Finance read registry, the
//! `readCommerceSettings1` chain of `commerce-joined-facts.ts`), and
//! `finance_rd_pos_startup_chart` / `finance_rd_pos_startup_accounts`
//! (Finance read registry). Field order follows the registered literals.
//!
//! The assembler (`application/startup_workspace`) stays untouched: its
//! `StartupWorkspacePorts` ports map onto these functions one-to-one
//! (see the lane report for the composition binding).

use crate::adapters::native_r3_l10_startup_facts::{REGISTERS_SQL, SETTINGS_SQL};
use crate::application::startup_workspace::{
    BootstrapRefs, EffectiveFinance, FinanceMasterSource, MasterChoices, RawOrgNode, RawProduct,
    RawWarehouse, WorkspaceFacts, WorkspaceSettings,
};
use crate::domain::startup::{PostingConfiguration, StartupBankAccount, StartupRegister};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Column, PgConnection, PgPool, Row, TypeInfo};

/// `commerce_rd_pos_startup_warehouses`, `?` translated to `$1`, `$2`, `$3`.
/// Caller binds `[company_id, branch_id, branch_id]`.
pub const WAREHOUSES_SQL: &str = "SELECT id,branch_id,code,name,status,version FROM commerce_warehouses WHERE company_id=$1 AND ($2::text IS NULL OR branch_id=$3) ORDER BY id";
/// `commerce_rd_pos_startup_products`, `?` translated to `$1`.
/// Caller binds `[company_id]`.
pub const PRODUCTS_SQL: &str = "SELECT id,sku,name,item_type,tracking_mode,unit,price_minor,tax_bps,status,version FROM commerce_products WHERE company_id=$1 ORDER BY id";
/// `commerce_rd_posting_mapping_state`, `?` translated to `$1`.
/// Caller binds `[company_id]`; output aliases fix the camelCase field set.
pub const MAPPING_SQL: &str = "SELECT chart_id \"chartId\",currency,receivable_account_id \"receivableAccountId\",payable_account_id \"payableAccountId\",revenue_account_id \"revenueAccountId\",inventory_account_id \"inventoryAccountId\",clearing_account_id \"clearingAccountId\",cogs_account_id \"cogsAccountId\",input_tax_account_id \"inputTaxAccountId\",output_tax_account_id \"outputTaxAccountId\",cash_account_id \"cashAccountId\" FROM commerce_settings WHERE company_id=$1";
/// `finance_starter_organization_nodes`, `?` translated to `$1`.
/// Caller binds `[company_id]`.
pub const ORG_NODES_SQL: &str = "SELECT id,kind,display_name FROM organization_nodes WHERE company_id=$1 AND kind IN ('branch','department') AND status='active' ORDER BY kind,id";
/// `finance_rd_commerce_settings_image`, `?` translated to `$1`.
/// Caller binds `[company_id]` and takes the first row.
pub const EFFECTIVE_SETTINGS_IMAGE_SQL: &str = "SELECT s.*,c.base_currency,d.id approved_sales_defaults_id,COALESCE(d.receivable_account_id,s.receivable_account_id) receivable_account_id,COALESCE(d.revenue_account_id,s.revenue_account_id) revenue_account_id,CASE WHEN d.id IS NOT NULL THEN d.tax_account_id ELSE s.output_tax_account_id END output_tax_account_id FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) s JOIN finance_charts c ON c.id=s.chart_id AND c.company_id=s.company_id AND c.status='active' LEFT JOIN finance_sales_defaults d ON d.company_id=s.company_id AND d.chart_id=s.chart_id AND d.currency=s.currency AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) WHERE s.company_id=$1";
/// `finance_rd_commerce_sales_defaults`, `?` translated to `$1`.
/// Caller binds `[company_id]` and takes the first row.
pub const EFFECTIVE_SALES_DEFAULTS_SQL: &str = "SELECT d.company_id,d.chart_id,d.currency,c.base_currency,d.id approved_sales_defaults_id,d.receivable_account_id,d.revenue_account_id,d.tax_account_id output_tax_account_id,NULL::text inventory_account_id,NULL::text cogs_account_id,NULL::text clearing_account_id,NULL::text payable_account_id,NULL::text input_tax_account_id,NULL::text cash_account_id FROM finance_sales_defaults d JOIN finance_charts c ON c.id=d.chart_id AND c.company_id=d.company_id AND c.status='active' WHERE d.company_id=$1 AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) ORDER BY d.created_at DESC,d.id LIMIT 1";
/// `finance_rd_money_settings_image`, `?` translated to `$1`..`$7`.
/// Caller binds `[chart_id, company_id, company_id, company_id, currency,
/// company_id, currency]` and takes the first row's `image` text.
pub const MONEY_SETTINGS_IMAGE_SQL: &str = "SELECT jsonb_build_object('chart',(SELECT to_jsonb(c) FROM finance_charts c WHERE c.id=$1 AND c.company_id=$2),'settings',(SELECT to_jsonb(s) FROM company_money_settings s WHERE s.company_id=$3),'scale',(SELECT to_jsonb(s) FROM company_currency_scales s WHERE s.company_id=$4 AND s.currency=$5),'rates',COALESCE((SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM company_fx_rates r WHERE r.company_id=$6 AND r.currency=$7),'[]'::jsonb))::text image";
/// `finance_rd_pos_startup_chart`, `?` translated to `$1`, `$2`.
/// Caller binds `[chart_id, company_id]`.
pub const STARTUP_CHART_SQL: &str = "SELECT id,base_currency,status,to_jsonb(c)::text source FROM finance_charts c WHERE id=$1 AND company_id=$2";
/// `finance_rd_pos_startup_accounts`, `?` translated to `$1`, `$2`.
/// Caller binds `[company_id, chart_id]`.
pub const STARTUP_ACCOUNTS_SQL: &str = "SELECT id,code,name,category,currency,control_kind,status,to_jsonb(a)::text source FROM finance_accounts a WHERE company_id=$1 AND chart_id=$2 ORDER BY id";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STARTUP_FACTS_UNAVAILABLE",
        "The native POS startup reader is unavailable.",
    )
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

fn opt_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<String>, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

fn int(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

/// Master choices on the caller's unit (`posStartupMasterChoices`):
/// warehouses bind `[company, branch, branch]`, products `[company]`, and
/// the mapping is the `commerce_rd_posting_mapping_state` row or `None`.
/// Decode is strict: a NULL/non-string mapping column fails as
/// unavailable instead of collapsing to `""` (the Commerce
/// `current_mapping` Value path stays composition's concern).
pub async fn master_choices(
    c: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
) -> Result<MasterChoices, BusinessError> {
    let warehouses = sqlx::query(WAREHOUSES_SQL)
        .bind(company)
        .bind(branch)
        .bind(branch)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .into_iter()
        .map(|row| {
            Ok(RawWarehouse {
                id: text(&row, "id")?,
                branch_id: text(&row, "branch_id")?,
                code: text(&row, "code")?,
                name: text(&row, "name")?,
                status: text(&row, "status")?,
                version: int(&row, "version")?,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let products = sqlx::query(PRODUCTS_SQL)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .into_iter()
        .map(|row| {
            Ok(RawProduct {
                id: text(&row, "id")?,
                sku: text(&row, "sku")?,
                name: text(&row, "name")?,
                item_type: text(&row, "item_type")?,
                tracking_mode: text(&row, "tracking_mode")?,
                unit: text(&row, "unit")?,
                price_minor: int(&row, "price_minor")?,
                tax_bps: int(&row, "tax_bps")?,
                status: text(&row, "status")?,
                version: int(&row, "version")?,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mapping = sqlx::query(MAPPING_SQL)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .map(|row| {
            Ok(PostingConfiguration {
                chart_id: text(&row, "chartId")?,
                currency: text(&row, "currency")?,
                receivable_account_id: text(&row, "receivableAccountId")?,
                payable_account_id: text(&row, "payableAccountId")?,
                revenue_account_id: text(&row, "revenueAccountId")?,
                inventory_account_id: text(&row, "inventoryAccountId")?,
                clearing_account_id: text(&row, "clearingAccountId")?,
                cogs_account_id: text(&row, "cogsAccountId")?,
                input_tax_account_id: text(&row, "inputTaxAccountId")?,
                output_tax_account_id: text(&row, "outputTaxAccountId")?,
                cash_account_id: text(&row, "cashAccountId")?,
            })
        })
        .transpose()?;
    Ok(MasterChoices {
        warehouses,
        products,
        mapping,
    })
}

/// Organization starter nodes on the caller's unit
/// (`financeStarterOrganizationNodes`): active branch/department rows for
/// the Company, ordered by kind then id (registered literal order).
pub async fn organization_nodes(
    c: &mut PgConnection,
    company: &str,
) -> Result<Vec<RawOrgNode>, BusinessError> {
    sqlx::query(ORG_NODES_SQL)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .into_iter()
        .map(|row| {
            Ok(RawOrgNode {
                id: text(&row, "id")?,
                kind: text(&row, "kind")?,
                display_name: text(&row, "display_name")?,
            })
        })
        .collect()
}

/// Settings prepared state + registers on the caller's unit (census W6a):
/// the retained `SETTINGS_SQL` / `REGISTERS_SQL` literals run here instead
/// of on the pool so the facts share the workspace snapshot. Registers
/// bind `[company, branch, branch]` (incoming actor branch, both slots).
pub async fn startup_facts(
    c: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
) -> Result<WorkspaceFacts, BusinessError> {
    let settings = sqlx::query(SETTINGS_SQL)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .map(|row| {
            Ok(WorkspaceSettings {
                version: int(&row, "version")?,
                accounting_prepared_by: opt_text(&row, "accounting_prepared_by")?,
                accounting_approved_by: opt_text(&row, "accounting_approved_by")?,
            })
        })
        .transpose()?;
    let registers = sqlx::query(REGISTERS_SQL)
        .bind(company)
        .bind(branch)
        .bind(branch)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .into_iter()
        .map(|row| {
            Ok(StartupRegister {
                id: text(&row, "id")?,
                branch_id: text(&row, "branch_id")?,
                warehouse_id: text(&row, "warehouse_id")?,
                name: text(&row, "name")?,
                mode: text(&row, "mode")?,
                active: row.try_get("active").map_err(|_| unavailable())?,
                version: int(&row, "version")?,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(WorkspaceFacts {
        settings,
        registers,
    })
}

/// Generic row projection for the effective-settings image: every column
/// becomes a JSON value by PostgreSQL type name (text/integer/boolean,
/// else null). Duplicate output names keep the last value, matching the
/// retained driver object (`receivable_account_id` arrives twice from
/// `s.*` plus the COALESCE alias).
pub(crate) fn row_value(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = match column.type_info().name() {
            "TEXT" | "VARCHAR" | "BPCHAR" | "NAME" => {
                let cell: Option<String> = row.try_get(name).ok().flatten();
                cell.map_or(serde_json::Value::Null, serde_json::Value::String)
            }
            "INT2" => {
                let cell: Option<i16> = row.try_get(name).ok().flatten();
                cell.map_or(serde_json::Value::Null, |value| {
                    serde_json::Value::from(i64::from(value))
                })
            }
            "INT4" => {
                let cell: Option<i32> = row.try_get(name).ok().flatten();
                cell.map_or(serde_json::Value::Null, |value| {
                    serde_json::Value::from(i64::from(value))
                })
            }
            "INT8" => {
                let cell: Option<i64> = row.try_get(name).ok().flatten();
                cell.map_or(serde_json::Value::Null, serde_json::Value::from)
            }
            "BOOL" => {
                let cell: Option<bool> = row.try_get(name).ok().flatten();
                cell.map_or(serde_json::Value::Null, serde_json::Value::Bool)
            }
            _ => serde_json::Value::Null,
        };
        map.insert(name.to_owned(), value);
    }
    serde_json::Value::Object(map)
}

/// The three effective fields the workspace compares, read off the decoded
/// effective row. Any missing/non-string field yields `None`, mirroring
/// the retained `finance?.effective?.chart_id === …` comparison failing.
fn effective_finance(row: &serde_json::Value) -> Option<EffectiveFinance> {
    Some(EffectiveFinance {
        chart_id: row.get("chart_id")?.as_str()?.to_owned(),
        currency: row.get("currency")?.as_str()?.to_owned(),
        base_currency: row.get("base_currency")?.as_str()?.to_owned(),
    })
}

/// Compact JSON object from `(name, rendered-value)` column pairs in
/// the order given. Duplicate names keep the first position with the
/// last value, matching the retained driver object (`receivable_account_id`
/// arrives twice from `s.*` plus the COALESCE alias). Rendering by hand
/// keeps SQL column order in any `serde_json` build (a `Map` would sort).
fn columns_json<'a>(columns: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let mut out: Vec<(&str, &str)> = Vec::new();
    for (name, value) in columns {
        if let Some(slot) = out.iter_mut().find(|(existing, _)| *existing == name) {
            slot.1 = value;
        } else {
            out.push((name, value));
        }
    }
    let parts: Vec<String> = out
        .iter()
        .map(|(name, value)| {
            format!(
                "{}:{value}",
                serde_json::to_string(name).expect("a Rust string always serializes as JSON")
            )
        })
        .collect();
    format!("{{{}}}", parts.join(","))
}

/// The effective row rendered directly in SQL column order (the image
/// string the retained `JSON.stringify([effective, reference])` hashes),
/// with the same type-based cell decoding as [`row_value`] but read by
/// column index so duplicate output names yield their own last value.
pub(crate) fn row_json(row: &sqlx::postgres::PgRow) -> String {
    let rendered: Vec<(String, String)> = row
        .columns()
        .iter()
        .enumerate()
        .map(|(index, column)| {
            let value = match column.type_info().name() {
                "TEXT" | "VARCHAR" | "BPCHAR" | "NAME" => row
                    .try_get::<Option<String>, _>(index)
                    .ok()
                    .flatten()
                    .map_or_else(
                        || "null".to_owned(),
                        |cell| {
                            serde_json::to_string(&cell)
                                .expect("a Rust string always serializes as JSON")
                        },
                    ),
                "INT2" => row
                    .try_get::<Option<i16>, _>(index)
                    .ok()
                    .flatten()
                    .map_or_else(|| "null".to_owned(), |cell| cell.to_string()),
                "INT4" => row
                    .try_get::<Option<i32>, _>(index)
                    .ok()
                    .flatten()
                    .map_or_else(|| "null".to_owned(), |cell| cell.to_string()),
                "INT8" => row
                    .try_get::<Option<i64>, _>(index)
                    .ok()
                    .flatten()
                    .map_or_else(|| "null".to_owned(), |cell| cell.to_string()),
                "BOOL" => row
                    .try_get::<Option<bool>, _>(index)
                    .ok()
                    .flatten()
                    .map_or_else(|| "null".to_owned(), |cell| cell.to_string()),
                _ => "null".to_owned(),
            };
            (column.name().to_owned(), value)
        })
        .collect();
    columns_json(
        rendered
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    )
}

/// Retained `JSON.stringify([effective, reference])` from the pre-rendered
/// effective-row JSON ([`row_json`], SQL column order) and the reference
/// string. Scalars escape via `serde_json`, exactly as the assembler
/// writes its other raw rows.
fn finance_image(effective_json: &str, reference: Option<&str>) -> String {
    let reference = reference.map_or_else(
        || "null".to_owned(),
        |value| serde_json::to_string(value).expect("a Rust string always serializes as JSON"),
    );
    format!("[{effective_json},{reference}]")
}

/// Pure assembly of `FinanceMasterSource` from the decoded effective row
/// (`readCommerceSettings1` chain result), its column-order JSON rendering
/// (`None`/`"null"` when no row exists), and the money-image reference.
fn assemble_finance(
    effective: Option<serde_json::Value>,
    effective_json: Option<String>,
    reference: Option<String>,
) -> FinanceMasterSource {
    let resolved = effective.as_ref().and_then(effective_finance);
    FinanceMasterSource {
        effective: resolved,
        image: finance_image(
            effective_json.as_deref().unwrap_or("null"),
            reference.as_deref(),
        ),
    }
}

/// Conditional Finance master source on the caller's unit (mapping present
/// only): effective settings via the settings-image read with the
/// sales-defaults fallback, in parallel with the money-settings image
/// (binds `[chart_id, company, company, company, currency, company,
/// currency]`), then the retained `[effective, reference]` image.
pub async fn finance_master_source_legacy(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    currency: &str,
) -> Result<FinanceMasterSource, BusinessError> {
    let effective = sqlx::query(EFFECTIVE_SETTINGS_IMAGE_SQL)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let (effective, effective_json) = match effective {
        Some(row) => (row_value(&row), Some(row_json(&row))),
        None => match sqlx::query(EFFECTIVE_SALES_DEFAULTS_SQL)
            .bind(company)
            .fetch_optional(&mut *c)
            .await
            .map_err(|_| unavailable())?
        {
            Some(row) => (row_value(&row), Some(row_json(&row))),
            None => (serde_json::Value::Null, None),
        },
    };
    let reference = sqlx::query(MONEY_SETTINGS_IMAGE_SQL)
        .bind(chart_id)
        .bind(company)
        .bind(company)
        .bind(company)
        .bind(currency)
        .bind(company)
        .bind(currency)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .map(|row| opt_text(&row, "image"))
        .transpose()?
        .flatten();
    Ok(assemble_finance(
        (effective != serde_json::Value::Null).then_some(effective),
        effective_json,
        reference,
    ))
}

#[derive(Clone, Debug, PartialEq)]
pub struct FinanceMasterFacts {
    pub effective: Option<serde_json::Value>,
    pub effective_json: Option<String>,
    pub reference: Option<String>,
}

pub fn finance_master_source_from_facts(facts: FinanceMasterFacts) -> FinanceMasterSource {
    assemble_finance(facts.effective, facts.effective_json, facts.reference)
}

pub async fn finance_master_source(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    currency: &str,
) -> Result<FinanceMasterSource, BusinessError> {
    finance_master_source_legacy(c, company, chart_id, currency).await
}

/// Decoded `finance_rd_pos_startup_chart` row (bootstrap derivation input).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BootstrapChart {
    pub base_currency: String,
    pub status: String,
    pub source: String,
}

/// Decoded `finance_rd_pos_startup_accounts` row (bootstrap derivation input).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BootstrapAccount {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: Option<String>,
    pub control_kind: String,
    pub status: String,
    pub source: String,
}

fn eligible(row: &BootstrapAccount, currency: &str) -> bool {
    row.status == "active"
        && row
            .currency
            .as_deref()
            .is_none_or(|value| value == currency)
}

/// Pure `posStartupBootstrapFinanceReferences` derivation: the six-role
/// readiness rule (cash/receivable/inventory `asset`, revenue `revenue`,
/// output tax `liability`, cogs `expense`; chart active with matching
/// base currency), bank accounts (eligible `asset` + `bank`), and the
/// `[chartSource, accountSources]` image.
fn assemble_bootstrap(
    chart: Option<BootstrapChart>,
    accounts: &[BootstrapAccount],
    mapping: &PostingConfiguration,
) -> BootstrapRefs {
    let roles: [(&str, &str); 6] = [
        (&mapping.cash_account_id, "asset"),
        (&mapping.receivable_account_id, "asset"),
        (&mapping.revenue_account_id, "revenue"),
        (&mapping.output_tax_account_id, "liability"),
        (&mapping.inventory_account_id, "asset"),
        (&mapping.cogs_account_id, "expense"),
    ];
    let ready = chart.as_ref().is_some_and(|row| {
        row.status == "active"
            && row.base_currency == mapping.currency
            && roles.iter().all(|(id, category)| {
                accounts.iter().any(|row| {
                    row.id == **id && row.category == *category && eligible(row, &mapping.currency)
                })
            })
    });
    let bank_accounts = accounts
        .iter()
        .filter(|row| {
            eligible(row, &mapping.currency)
                && row.category == "asset"
                && row.control_kind == "bank"
        })
        .map(|row| StartupBankAccount {
            id: row.id.clone(),
            code: row.code.clone(),
            name: row.name.clone(),
        })
        .collect();
    let chart_source = chart.as_ref().map_or(serde_json::Value::Null, |row| {
        serde_json::Value::String(row.source.clone())
    });
    let sources: Vec<serde_json::Value> = accounts
        .iter()
        .map(|row| serde_json::Value::String(row.source.clone()))
        .collect();
    BootstrapRefs {
        ready,
        bank_accounts,
        image: serde_json::json!([chart_source, sources]).to_string(),
    }
}

/// Conditional bootstrap Finance references on the caller's unit (mapping
/// present only): chart binds `[mapping.chart_id, company]`, accounts bind
/// `[company, mapping.chart_id]`.
pub async fn bootstrap_refs_legacy(
    c: &mut PgConnection,
    company: &str,
    mapping: &PostingConfiguration,
) -> Result<BootstrapRefs, BusinessError> {
    let chart = sqlx::query(STARTUP_CHART_SQL)
        .bind(&mapping.chart_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .map(|row| {
            Ok(BootstrapChart {
                base_currency: text(&row, "base_currency")?,
                status: text(&row, "status")?,
                source: text(&row, "source")?,
            })
        })
        .transpose()?;
    let accounts = sqlx::query(STARTUP_ACCOUNTS_SQL)
        .bind(company)
        .bind(&mapping.chart_id)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .into_iter()
        .map(|row| {
            Ok(BootstrapAccount {
                id: text(&row, "id")?,
                code: text(&row, "code")?,
                name: text(&row, "name")?,
                category: text(&row, "category")?,
                currency: opt_text(&row, "currency")?,
                control_kind: text(&row, "control_kind")?,
                status: text(&row, "status")?,
                source: text(&row, "source")?,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(assemble_bootstrap(chart, &accounts, mapping))
}

#[derive(Clone, Debug, PartialEq)]
pub struct BootstrapFacts {
    pub chart: Option<BootstrapChart>,
    pub accounts: Vec<BootstrapAccount>,
}

pub fn bootstrap_refs_from_facts(facts: BootstrapFacts, mapping: &PostingConfiguration) -> BootstrapRefs {
    let BootstrapFacts { chart, accounts } = facts;
    assemble_bootstrap(chart, &accounts, mapping)
}

pub async fn bootstrap_refs(
    c: &mut PgConnection,
    company: &str,
    mapping: &PostingConfiguration,
) -> Result<BootstrapRefs, BusinessError> {
    bootstrap_refs_legacy(c, company, mapping).await
}

/// Pool-backed twin of the reads above, mirroring `PgStartupFactsRead`:
/// each method acquires one pooled connection. The workspace ports should
/// prefer the `&mut PgConnection` functions on the serializable Holding
/// unit (census W6a); this wrapper serves pool-only composition.
pub struct PgStartupWorkspaceFactsRead {
    pool: PgPool,
}

impl PgStartupWorkspaceFactsRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool: pool.raw().clone(),
        }
    }

    async fn conn(&self) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, BusinessError> {
        self.pool.acquire().await.map_err(|_| unavailable())
    }

    pub async fn master_choices(
        &self,
        company: &str,
        branch: Option<&str>,
    ) -> Result<MasterChoices, BusinessError> {
        let mut conn = self.conn().await?;
        master_choices(&mut conn, company, branch).await
    }

    pub async fn organization_nodes(
        &self,
        company: &str,
    ) -> Result<Vec<RawOrgNode>, BusinessError> {
        let mut conn = self.conn().await?;
        organization_nodes(&mut conn, company).await
    }

    pub async fn startup_facts(
        &self,
        company: &str,
        branch: Option<&str>,
    ) -> Result<WorkspaceFacts, BusinessError> {
        let mut conn = self.conn().await?;
        startup_facts(&mut conn, company, branch).await
    }

    pub async fn finance_master_source(
        &self,
        company: &str,
        chart_id: &str,
        currency: &str,
    ) -> Result<FinanceMasterSource, BusinessError> {
        let mut conn = self.conn().await?;
        finance_master_source_legacy(&mut conn, company, chart_id, currency).await
    }

    pub fn finance_master_source_from_facts(
        &self,
        facts: FinanceMasterFacts,
    ) -> FinanceMasterSource {
        finance_master_source_from_facts(facts)
    }

    pub async fn bootstrap_refs(
        &self,
        company: &str,
        mapping: &PostingConfiguration,
    ) -> Result<BootstrapRefs, BusinessError> {
        let mut conn = self.conn().await?;
        bootstrap_refs_legacy(&mut conn, company, mapping).await
    }

    pub fn bootstrap_refs_from_facts(
        &self,
        facts: BootstrapFacts,
        mapping: &PostingConfiguration,
    ) -> BootstrapRefs {
        bootstrap_refs_from_facts(facts, mapping)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapping() -> PostingConfiguration {
        PostingConfiguration {
            chart_id: "chart-1".into(),
            currency: "THB".into(),
            receivable_account_id: "acc-receivable".into(),
            payable_account_id: "acc-payable".into(),
            revenue_account_id: "acc-revenue".into(),
            inventory_account_id: "acc-inventory".into(),
            clearing_account_id: "acc-clearing".into(),
            cogs_account_id: "acc-cogs".into(),
            input_tax_account_id: "acc-input-tax".into(),
            output_tax_account_id: "acc-output-tax".into(),
            cash_account_id: "acc-cash".into(),
        }
    }

    fn account(id: &str, category: &str, control_kind: &str) -> BootstrapAccount {
        BootstrapAccount {
            id: id.into(),
            code: format!("code-{id}"),
            name: format!("name-{id}"),
            category: category.into(),
            currency: None,
            control_kind: control_kind.into(),
            status: "active".into(),
            source: format!("src-{id}"),
        }
    }

    fn six_roles() -> Vec<BootstrapAccount> {
        vec![
            account("acc-cash", "asset", "bank"),
            account("acc-receivable", "asset", "receivable"),
            account("acc-revenue", "revenue", "none"),
            account("acc-output-tax", "liability", "none"),
            account("acc-inventory", "asset", "none"),
            account("acc-cogs", "expense", "none"),
        ]
    }

    fn chart(status: &str, base_currency: &str) -> BootstrapChart {
        BootstrapChart {
            base_currency: base_currency.into(),
            status: status.into(),
            source: "chart-source".into(),
        }
    }

    #[test]
    fn sql_literals_are_positional_twins_of_registered_kinds() {
        assert_eq!(
            WAREHOUSES_SQL,
            "SELECT id,branch_id,code,name,status,version FROM commerce_warehouses WHERE company_id=$1 AND ($2::text IS NULL OR branch_id=$3) ORDER BY id"
        );
        assert_eq!(
            PRODUCTS_SQL,
            "SELECT id,sku,name,item_type,tracking_mode,unit,price_minor,tax_bps,status,version FROM commerce_products WHERE company_id=$1 ORDER BY id"
        );
        assert!(MAPPING_SQL.starts_with("SELECT chart_id \"chartId\",currency,"));
        assert!(MAPPING_SQL.ends_with(
            "cash_account_id \"cashAccountId\" FROM commerce_settings WHERE company_id=$1"
        ));
        assert_eq!(
            ORG_NODES_SQL,
            "SELECT id,kind,display_name FROM organization_nodes WHERE company_id=$1 AND kind IN ('branch','department') AND status='active' ORDER BY kind,id"
        );
        assert!(
            EFFECTIVE_SETTINGS_IMAGE_SQL
                .contains("FROM commerce_settings) s JOIN finance_charts c")
        );
        assert!(EFFECTIVE_SETTINGS_IMAGE_SQL.ends_with("WHERE s.company_id=$1"));
        assert!(
            EFFECTIVE_SALES_DEFAULTS_SQL
                .contains("FROM finance_sales_defaults d JOIN finance_charts c")
        );
        assert!(EFFECTIVE_SALES_DEFAULTS_SQL.ends_with("ORDER BY d.created_at DESC,d.id LIMIT 1"));
        assert!(MONEY_SETTINGS_IMAGE_SQL.contains("WHERE c.id=$1 AND c.company_id=$2"));
        assert!(MONEY_SETTINGS_IMAGE_SQL.contains("WHERE r.company_id=$6 AND r.currency=$7"));
        assert_eq!(
            STARTUP_CHART_SQL,
            "SELECT id,base_currency,status,to_jsonb(c)::text source FROM finance_charts c WHERE id=$1 AND company_id=$2"
        );
        assert_eq!(
            STARTUP_ACCOUNTS_SQL,
            "SELECT id,code,name,category,currency,control_kind,status,to_jsonb(a)::text source FROM finance_accounts a WHERE company_id=$1 AND chart_id=$2 ORDER BY id"
        );
        // Settings/registers literals are reused, not duplicated.
        assert!(SETTINGS_SQL.contains("pos_settings"));
        assert!(REGISTERS_SQL.contains("pos_registers"));
    }

    #[test]
    fn finance_assembly_extracts_effective_and_images() {
        let effective = serde_json::json!({
            "chart_id": "chart-1",
            "currency": "THB",
            "base_currency": "THB",
            "company_id": "company-1",
        });
        // Pre-rendered by `row_json` in SQL column order (company_id from
        // `s.*` first, base_currency from the join last), never sorted.
        let effective_json = "{\"company_id\":\"company-1\",\"chart_id\":\"chart-1\",\
                              \"currency\":\"THB\",\"base_currency\":\"THB\"}";
        let source = assemble_finance(
            Some(effective),
            Some(effective_json.into()),
            Some("money-image".into()),
        );
        assert_eq!(
            source.effective,
            Some(EffectiveFinance {
                chart_id: "chart-1".into(),
                currency: "THB".into(),
                base_currency: "THB".into(),
            })
        );
        assert_eq!(
            source.image,
            "[{\"company_id\":\"company-1\",\"chart_id\":\"chart-1\",\"currency\":\"THB\",\"base_currency\":\"THB\"},\"money-image\"]"
        );

        let missing = assemble_finance(None, None, None);
        assert_eq!(missing.effective, None);
        assert_eq!(missing.image, "[null,null]");

        // Wrong-typed / missing fields fail the comparison, as retained.
        let partial = assemble_finance(
            Some(serde_json::json!({"chart_id": 7})),
            Some("{\"chart_id\":7}".into()),
            None,
        );
        assert_eq!(partial.effective, None);
    }

    #[test]
    fn columns_json_keeps_column_order_and_last_duplicate() {
        // `EFFECTIVE_SETTINGS_IMAGE_SQL` shape: `s.*` columns first, then
        // `base_currency`; the COALESCE `receivable_account_id` alias
        // repeats a `s.*` name and wins the value at the first position.
        let columns = [
            ("company_id", "\"company-1\""),
            ("chart_id", "\"chart-1\""),
            ("receivable_account_id", "\"acc-old\""),
            ("base_currency", "\"THB\""),
            ("receivable_account_id", "\"acc-receivable\""),
        ];
        assert_eq!(
            columns_json(columns.into_iter()),
            "{\"company_id\":\"company-1\",\"chart_id\":\"chart-1\",\
             \"receivable_account_id\":\"acc-receivable\",\"base_currency\":\"THB\"}"
        );
        assert_eq!(columns_json(Vec::<(&str, &str)>::new().into_iter()), "{}");
    }

    #[test]
    fn bootstrap_ready_requires_chart_and_all_six_roles() {
        let ready = assemble_bootstrap(Some(chart("active", "THB")), &six_roles(), &mapping());
        assert!(ready.ready);
        assert_eq!(ready.bank_accounts.len(), 1);
        assert_eq!(ready.bank_accounts[0].id, "acc-cash");
        assert_eq!(
            ready.image,
            "[\"chart-source\",[\"src-acc-cash\",\"src-acc-receivable\",\"src-acc-revenue\",\"src-acc-output-tax\",\"src-acc-inventory\",\"src-acc-cogs\"]]"
        );

        // Inactive chart, wrong base currency, missing chart: never ready.
        assert!(!assemble_bootstrap(Some(chart("draft", "THB")), &six_roles(), &mapping()).ready);
        assert!(!assemble_bootstrap(Some(chart("active", "USD")), &six_roles(), &mapping()).ready);
        let no_chart = assemble_bootstrap(None, &six_roles(), &mapping());
        assert!(!no_chart.ready);
        assert!(no_chart.image.starts_with("[null,"));

        // One role with the wrong category breaks readiness.
        let mut wrong = six_roles();
        wrong[5].category = "asset".into();
        assert!(!assemble_bootstrap(Some(chart("active", "THB")), &wrong, &mapping()).ready);
    }

    #[test]
    fn bootstrap_eligibility_currency_and_status() {
        let mut accounts = six_roles();
        // Null currency stays eligible; matching currency stays eligible.
        accounts[0].currency = Some("THB".into());
        // Foreign-currency role is ineligible even when active.
        accounts[1].currency = Some("USD".into());
        // Inactive bank account leaves bankAccounts but the cash role uses
        // accounts[0], so flip eligibility on the bank copy instead:
        let refs = assemble_bootstrap(Some(chart("active", "THB")), &accounts, &mapping());
        assert!(!refs.ready);
        assert_eq!(refs.bank_accounts.len(), 1);

        let mut inactive_bank = six_roles();
        inactive_bank[0].status = "archived".into();
        let refs = assemble_bootstrap(Some(chart("active", "THB")), &inactive_bank, &mapping());
        assert!(!refs.ready);
        assert!(refs.bank_accounts.is_empty());
    }

    #[test]
    fn supplied_finance_facts_assemble_without_sql() {
        let source = finance_master_source_from_facts(FinanceMasterFacts {
            effective: Some(serde_json::json!({
                "chart_id": "chart-1",
                "currency": "THB",
                "base_currency": "THB",
            })),
            effective_json: Some("{\"chart_id\":\"chart-1\"}".into()),
            reference: None,
        });
        assert_eq!(
            source.effective,
            Some(EffectiveFinance {
                chart_id: "chart-1".into(),
                currency: "THB".into(),
                base_currency: "THB".into(),
            })
        );
        assert_eq!(source.image, "[{\"chart_id\":\"chart-1\"},null]");

        let empty = finance_master_source_from_facts(FinanceMasterFacts {
            effective: None,
            effective_json: None,
            reference: None,
        });
        assert_eq!(empty.effective, None);
        assert_eq!(empty.image, "[null,null]");
    }

    #[test]
    fn supplied_bootstrap_facts_assemble_without_sql() {
        let refs = bootstrap_refs_from_facts(
            BootstrapFacts {
                chart: Some(chart("active", "THB")),
                accounts: six_roles(),
            },
            &mapping(),
        );
        assert!(refs.ready);
        assert_eq!(refs.bank_accounts.len(), 1);

        let empty = bootstrap_refs_from_facts(
            BootstrapFacts {
                chart: None,
                accounts: Vec::new(),
            },
            &mapping(),
        );
        assert!(!empty.ready);
        assert!(empty.bank_accounts.is_empty());
        assert_eq!(empty.image, "[null,[]]");
    }
}
