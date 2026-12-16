//! In-crate Postgres implementation of the initial-physical source
//! port.
//!
//! Each statement is the byte-identical owner SQL retained from the
//! replaced TypeScript fan-out (Commerce `initial-physical-stock-count-sources`,
//! Finance `initial-physical-stock-count-sources` +
//! `inventory-counts-sources`, Organization finance-starter nodes),
//! with only `?` numbered into sqlx placeholders and a `jsonb`
//! transport wrapper. The stock-history probe runs the registered
//! `inventory_rd_stock_history_exists` plan. All reads run on the
//! caller's connection: no transaction is opened here and no
//! predicate is accepted from a caller.
//!
//! Census: row key order and timestamp rendering inside the goods/
//! masters images follow Postgres `to_jsonb` text, so a context key
//! is only guaranteed consistent between this native workspace and
//! this native seed capture on the same connection shape.

use crate::adapters::flow_purchase_guard::statement_sql;
use crate::adapters::native_command_sql::{
    RD_SCHEMA_READY_MANUFACTURING, RD_SCHEMA_READY_POS, RD_STOCK_HISTORY_EXISTS,
};
use crate::adapters::native_initial_physical_reads::application::{
    FinanceFacts, InitialChoices, InitialPhysicalSourcePort,
};
use crate::adapters::native_initial_physical_reads::domain::unavailable;
use erpx_platform_runtime_server::public::http_support::serde_json::Value;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, PgConnection};

/// `commerce_rd_initial_stock_source` — binds `[company_id]`.
pub const SQL_GOODS: &str = r#"SELECT s.*,r.command_id goods_setup_command_id,r.request_hash goods_setup_request_hash
  FROM commerce_settings s JOIN command_receipts r ON r.record_id=s.company_id
   AND r.operation='commerce.sales-goods-posting-setup.initialize'
   AND r.authority_json::jsonb->>'companyId'=s.company_id
   AND r.result_json::jsonb->>'id'=s.company_id AND r.result_json::jsonb->>'status'='configured'
   AND r.result_json::jsonb->>'version'='1'
  WHERE s.company_id=? ORDER BY r.created_at,r.command_id LIMIT 1"#;
/// `commerce_rd_pos_initial_stock_source` — binds
/// `[warehouse_id?, warehouse_id?, company_id]` (POS variant goods,
/// byte-identical to the Commerce retained statement).
pub const SQL_POS_GOODS: &str = r#"SELECT settings.*,mapping.command_id pos_setup_command_id,mapping.request_hash pos_setup_request_hash,accounting.bootstrap_receipt_id,accounting.bootstrap_request_hash,accounting.bootstrap_audit_id,accounting.approval_receipt_id,accounting.approval_request_hash,accounting.approval_audit_id,accounting.accounting_image_hash,accounting.accounting_image,accounting.company_id IS NOT NULL accounting_approved
 FROM commerce_settings settings JOIN command_receipts mapping ON mapping.record_id=settings.company_id AND mapping.operation='commerce.pos-posting-setup.initialize' AND mapping.authority_json::jsonb->>'companyId'=settings.company_id AND mapping.result_json::jsonb->>'id'=settings.company_id AND mapping.result_json::jsonb->>'status'='configured' AND mapping.result_json::jsonb->>'version'='1'
 LEFT JOIN (SELECT settings.company_id,register.warehouse_id,register.branch_id,settings.currency,settings.accounts_json,
 bootstrap.id bootstrap_receipt_id,bootstrap.request_hash bootstrap_request_hash,bootstrap_audit.id bootstrap_audit_id,
 approval.id approval_receipt_id,approval.request_hash approval_request_hash,approval_audit.id approval_audit_id,
 encode(sha256(convert_to(jsonb_build_object('currency',settings.currency,'accounts',settings.accounts_json::jsonb,'preparedBy',settings.accounting_prepared_by,'approvedBy',settings.accounting_approved_by,'register',to_jsonb(register))::text,'UTF8')),'hex') accounting_image_hash,
 jsonb_build_object('settings',to_jsonb(settings),'register',to_jsonb(register),'bootstrap',to_jsonb(bootstrap),'bootstrapAudit',to_jsonb(bootstrap_audit),'approval',to_jsonb(approval),'approvalAudit',to_jsonb(approval_audit))::text accounting_image
 FROM pos_settings settings JOIN pos_registers register ON register.company_id=settings.company_id AND register.active
 JOIN pos_audit bootstrap_audit ON bootstrap_audit.company_id=settings.company_id AND bootstrap_audit.record_id=settings.company_id AND bootstrap_audit.operation='settings.bootstrap' AND bootstrap_audit.branch_id IS NULL AND bootstrap_audit.actor_id=settings.accounting_prepared_by
 JOIN pos_receipts bootstrap ON bootstrap.company_id=settings.company_id AND bootstrap.result_json::jsonb=bootstrap_audit.details_json::jsonb->'result' AND bootstrap.result_json::jsonb->>'id'=settings.company_id AND bootstrap.result_json::jsonb->>'registerId'=register.id AND bootstrap.result_json::jsonb->>'warehouseId'=register.warehouse_id
 JOIN pos_audit approval_audit ON approval_audit.company_id=settings.company_id AND approval_audit.record_id=settings.company_id AND approval_audit.operation='accounting.approve' AND approval_audit.branch_id IS NULL AND approval_audit.actor_id=settings.accounting_approved_by AND approval_audit.actor_id<>bootstrap_audit.actor_id
 JOIN pos_receipts approval ON approval.company_id=settings.company_id AND approval.result_json::jsonb=approval_audit.details_json::jsonb->'result' AND approval.result_json::jsonb->>'id'=settings.company_id AND approval.result_json::jsonb->>'state'='approved'
 WHERE settings.accounting_prepared_by IS NOT NULL AND settings.accounting_approved_by IS NOT NULL) accounting ON accounting.company_id=settings.company_id AND accounting.currency=settings.currency AND accounting.accounts_json::jsonb->>'chartId'=settings.chart_id AND accounting.accounts_json::jsonb->>'inventory'=settings.inventory_account_id AND (?::text IS NULL OR accounting.warehouse_id=?)
 WHERE settings.company_id=? ORDER BY mapping.created_at,mapping.command_id,accounting.bootstrap_receipt_id,accounting.approval_receipt_id LIMIT 1"#;
/// `commerce_rd_mfg_initial_stock_source` — binds `[company_id]`.
/// Byte-identical to the Commerce registry statement
/// `SQL_MFG_INITIAL_STOCK_SOURCE`
/// (`modules/commerce/server/src/adapters/native_commerce_read_sql.rs`,
/// kind `RD_MFG_INITIAL_STOCK_SOURCE`, bind_count 1): accepts
/// `commerce.manufacturing-posting-setup.initialize` or
/// `.confirm-existing` with the `_manufacturingExistingPostingSetup`
/// marker, joins the THB chart; aliases
/// `manufacturing_setup_command_id` / `manufacturing_setup_request_hash`.
pub const SQL_MFG_GOODS: &str = r#"SELECT s.*,r.command_id manufacturing_setup_command_id,r.request_hash manufacturing_setup_request_hash
 FROM commerce_settings s JOIN (SELECT r.* FROM command_receipts r WHERE
 (r.operation='commerce.manufacturing-posting-setup.initialize' AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='configured' AND r.result_json::jsonb->>'version'='1' AND r.authority_json::jsonb->>'companyId'=r.record_id)
 OR (r.operation='commerce.manufacturing-posting-setup.confirm-existing' AND jsonb_exists(r.result_json::jsonb,'_manufacturingExistingPostingSetup')
 AND r.authority_json::jsonb->>'companyId'=r.record_id AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='confirmed-existing' AND r.result_json::jsonb->>'version'='1'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'kind'='manufacturing-existing-posting-setup'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'companyId'=r.record_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'confirmationCommandId'=r.command_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'company_id'=r.record_id)) r ON r.record_id=s.company_id
 AND (r.operation='commerce.manufacturing-posting-setup.initialize' OR to_regclass('commerce_mfg_existing_posting_confirmations') IS NOT NULL AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'=to_jsonb(s))
 JOIN finance_charts chart ON chart.id=s.chart_id AND chart.company_id=s.company_id AND chart.base_currency='THB'
 WHERE s.company_id=? ORDER BY r.created_at,r.command_id LIMIT 1"#;
/// Lane28 manufacturing history — binds
/// `[$1 company, $2 warehouse, $3 product]`.
/// Byte-identical to `STOCK_HISTORY_SQL`
/// (`modules/manufacturing/server/src/adapters/native_lane_28/domain.rs`,
/// sha256 `f0c4bf5922861bd1152a965183c89f9175125d30af2eab2c3c600ebd02c289cf`).
/// Already `$n`-numbered: bind directly, do not pass through
/// `numbered()`.
pub const SQL_MFG_STOCK_HISTORY: &str = "SELECT EXISTS(SELECT 1 FROM manufacturing_material_reservations r JOIN manufacturing_orders o ON o.id=r.order_id WHERE o.company_id=$1 AND r.warehouse_id=$2 AND r.product_id=$3) OR EXISTS(SELECT 1 FROM manufacturing_inventory_moves m JOIN manufacturing_orders o ON o.id=m.order_id WHERE o.company_id=$1 AND m.warehouse_id=$2 AND m.product_id=$3) AS history";
/// `commerce_rd_initial_count_warehouses` — binds `[company, branch, branch]`.
pub const SQL_WAREHOUSES_CHOICES: &str = "SELECT id,name,branch_id FROM commerce_warehouses WHERE company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?) ORDER BY name,id";
/// `commerce_rd_count_active_stock_products` — binds `[company_id]`.
pub const SQL_PRODUCTS_CHOICES: &str = "SELECT id,sku,name,unit,tracking_mode FROM commerce_products WHERE company_id=? AND status='active' AND item_type='stock' ORDER BY sku,id";
/// `commerce_rd_warehouse_active` — binds `[warehouse, company, branch, branch]`.
pub const SQL_WAREHOUSE_ACTIVE: &str = "SELECT * FROM commerce_warehouses WHERE id=? AND company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?)";
/// `commerce_rd_initial_count_stock_product` — binds `[product, company]`.
pub const SQL_PRODUCT_ACTIVE: &str = "SELECT * FROM commerce_products WHERE id=? AND company_id=? AND status='active' AND item_type='stock'";
/// `finance_rd_count_variance_config` — binds `[company_id]`.
pub const SQL_VARIANCE_CONFIG: &str = r#"SELECT s.*,c.base_currency currency,a.id variance_account_id FROM commerce_settings s JOIN finance_charts c ON c.id=s.chart_id AND c.company_id=s.company_id JOIN finance_accounts a ON a.chart_id=s.chart_id AND a.company_id=s.company_id AND a.currency=c.base_currency AND a.code='5400' AND a.category='expense' AND a.status='active' WHERE s.company_id=?"#;
/// `finance_rd_open_period_ids` — binds `[company, date, date]`.
pub const SQL_OPEN_PERIODS: &str = "SELECT id FROM finance_periods WHERE company_id=? AND state='open' AND start_date<=? AND end_date>=?";
/// `finance_rd_initial_stock_count_image` — binds
/// `[date, date, inventory_account, variance_account, chart, company]`.
pub const SQL_FINANCE_IMAGE: &str = "SELECT jsonb_build_object('chart',to_jsonb(c),'inventory',to_jsonb(i),'variance',to_jsonb(a),'periods',COALESCE((SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM finance_periods p WHERE p.company_id=c.company_id AND p.state='open' AND p.start_date<=? AND p.end_date>=?),'[]'::jsonb))::text image FROM finance_charts c JOIN finance_accounts i ON i.id=? AND i.company_id=c.company_id AND i.chart_id=c.id AND i.currency=c.base_currency AND i.category='asset' AND i.control_kind='none' AND i.status='active' JOIN finance_accounts a ON a.id=? AND a.company_id=c.company_id AND a.chart_id=c.id AND a.currency=c.base_currency AND a.category='expense' AND a.code='5400' AND a.status='active' WHERE c.id=? AND c.company_id=? AND c.status='active'";
/// `finance_starter_organization_nodes` — binds `[company_id]`.
pub const SQL_ORG_NODES: &str = "SELECT id,kind,display_name FROM organization_nodes WHERE company_id=? AND kind IN ('branch','department') AND status='active' ORDER BY kind,id";

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Number the retained `?` placeholders in bind order.
fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn rows_statement(inner_sql: &str, alias: &str) -> String {
    format!(
        "SELECT COALESCE(jsonb_agg(to_jsonb({alias})),'[]'::jsonb)::text \
         FROM ({inner_sql}) {alias}"
    )
}

fn first_statement(inner_sql: &str, alias: &str) -> String {
    format!("SELECT to_jsonb({alias})::text FROM ({inner_sql}) {alias}")
}

async fn rows(
    connection: &mut PgConnection,
    sql: &str,
    binds: &[Option<String>],
) -> TxResult<Vec<Value>> {
    let mut query = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql));
    for bind in binds {
        query = match bind {
            Some(text) => query.bind(text.clone()),
            None => query.bind(Option::<String>::None),
        };
    }
    let text: String = query
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    serde_json::from_str(&text).map_err(|_| PgTransactionError::Business(unavailable()))
}

async fn first(
    connection: &mut PgConnection,
    sql: &str,
    binds: &[Option<String>],
) -> TxResult<Option<Value>> {
    let mut query = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql));
    for bind in binds {
        query = match bind {
            Some(text) => query.bind(text.clone()),
            None => query.bind(Option::<String>::None),
        };
    }
    let text: Option<String> = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    text.map(|text| serde_json::from_str(&text))
        .transpose()
        .map_err(|_| PgTransactionError::Business(unavailable()))
}

fn opt(value: &str) -> Option<String> {
    Some(value.to_owned())
}

fn text_of(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    }
}

/// Retained finance image fallback: `JSON.stringify([null, periods])`.
fn fallback_image(periods: &[Value]) -> String {
    serde_json::json!([Value::Null, periods]).to_string()
}

/// In-crate Commerce/Finance/Organization selection-source reader
/// bound by composition; every read runs on the caller's connection.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgInitialPhysicalSourcePort;

impl PgInitialPhysicalSourcePort {
    pub fn new() -> Self {
        Self
    }
}

impl InitialPhysicalSourcePort for PgInitialPhysicalSourcePort {
    fn goods<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
    ) -> PgWorkFuture<'a, Option<Value>, BusinessError> {
        Box::pin(async move {
            let sql = first_statement(&numbered(SQL_GOODS), "__initial_goods");
            first(connection, &sql, &[opt(company)]).await
        })
    }

    fn pos_goods<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        warehouse_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, Option<Value>, BusinessError> {
        Box::pin(async move {
            let sql = first_statement(&numbered(SQL_POS_GOODS), "__initial_pos_goods");
            first(
                connection,
                &sql,
                &[
                    warehouse_id.map(str::to_owned),
                    warehouse_id.map(str::to_owned),
                    opt(company),
                ],
            )
            .await
        })
    }

    fn pos_schema_ready<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            let sql = statement_sql(RD_SCHEMA_READY_POS);
            sqlx::query_scalar::<_, bool>(AssertSqlSafe(sql.as_str()))
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))
        })
    }

    fn mfg_goods<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
    ) -> PgWorkFuture<'a, Option<Value>, BusinessError> {
        Box::pin(async move {
            let sql = first_statement(&numbered(SQL_MFG_GOODS), "__initial_mfg_goods");
            first(connection, &sql, &[opt(company)]).await
        })
    }

    fn mfg_schema_ready<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            let sql = statement_sql(RD_SCHEMA_READY_MANUFACTURING);
            sqlx::query_scalar::<_, bool>(AssertSqlSafe(sql.as_str()))
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))
        })
    }

    fn mfg_prior_history<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        warehouse_id: &'a str,
        product_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            let lane28 = sqlx::query_scalar::<_, bool>(AssertSqlSafe(SQL_MFG_STOCK_HISTORY))
                .bind(company)
                .bind(warehouse_id)
                .bind(product_id)
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            if lane28 {
                return Ok(true);
            }
            self.prior_history(connection, warehouse_id, product_id)
                .await
        })
    }

    fn masters<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        branch: Option<&'a str>,
        warehouse_id: &'a str,
        product_id: &'a str,
    ) -> PgWorkFuture<'a, Option<(Value, Value)>, BusinessError> {
        Box::pin(async move {
            let warehouse_sql =
                first_statement(&numbered(SQL_WAREHOUSE_ACTIVE), "__initial_warehouse");
            let warehouse = first(
                connection,
                &warehouse_sql,
                &[
                    opt(warehouse_id),
                    opt(company),
                    branch.map(str::to_owned),
                    branch.map(str::to_owned),
                ],
            )
            .await?;
            let product_sql = first_statement(&numbered(SQL_PRODUCT_ACTIVE), "__initial_product");
            let product = first(connection, &product_sql, &[opt(product_id), opt(company)]).await?;
            Ok(match (warehouse, product) {
                (Some(warehouse), Some(product)) => Some((warehouse, product)),
                _ => None,
            })
        })
    }

    fn finance<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        date: &'a str,
    ) -> PgWorkFuture<'a, FinanceFacts, BusinessError> {
        Box::pin(async move {
            let config_sql =
                first_statement(&numbered(SQL_VARIANCE_CONFIG), "__initial_finance_config");
            let config = first(connection, &config_sql, &[opt(company)]).await?;
            let periods_sql = rows_statement(&numbered(SQL_OPEN_PERIODS), "__initial_periods");
            let periods = rows(
                connection,
                &periods_sql,
                &[opt(company), opt(date), opt(date)],
            )
            .await?;
            let period = if periods.len() == 1 {
                Some(periods[0].clone())
            } else {
                None
            };
            let Some(config) = config else {
                return Ok(FinanceFacts {
                    config: None,
                    period,
                    image: fallback_image(&periods),
                });
            };
            let image_sql = numbered(SQL_FINANCE_IMAGE);
            let mut query = sqlx::query_scalar::<_, String>(AssertSqlSafe(image_sql.as_str()));
            query = query
                .bind(date)
                .bind(date)
                .bind(
                    text_of(&config, "inventory_account_id")
                        .ok_or_else(|| PgTransactionError::Business(unavailable()))?,
                )
                .bind(
                    text_of(&config, "variance_account_id")
                        .ok_or_else(|| PgTransactionError::Business(unavailable()))?,
                )
                .bind(
                    text_of(&config, "chart_id")
                        .ok_or_else(|| PgTransactionError::Business(unavailable()))?,
                )
                .bind(company);
            let image: Option<String> = query
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            Ok(match image {
                Some(image) => FinanceFacts {
                    config: Some(config),
                    period,
                    image,
                },
                None => FinanceFacts {
                    config: None,
                    period,
                    image: fallback_image(&periods),
                },
            })
        })
    }

    fn prior_history<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        warehouse_id: &'a str,
        product_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            // Retained binds: three warehouse/product pair repeats
            // per existence arm, then the excluded count id twice
            // (null outside the seed capture).
            let mut binds: Vec<Option<String>> = Vec::with_capacity(14);
            for _ in 0..6 {
                binds.push(opt(warehouse_id));
                binds.push(opt(product_id));
            }
            binds.push(None);
            binds.push(None);
            let sql = statement_sql(RD_STOCK_HISTORY_EXISTS);
            let mut query = sqlx::query_scalar::<_, bool>(AssertSqlSafe(sql.as_str()));
            for bind in &binds {
                query = match bind {
                    Some(text) => query.bind(text.clone()),
                    None => query.bind(Option::<String>::None),
                };
            }
            query
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))
        })
    }

    fn choices<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> PgWorkFuture<'a, InitialChoices, BusinessError> {
        Box::pin(async move {
            let warehouses_sql = rows_statement(
                &numbered(SQL_WAREHOUSES_CHOICES),
                "__initial_choice_warehouses",
            );
            let warehouses = rows(
                connection,
                &warehouses_sql,
                &[
                    opt(company),
                    branch.map(str::to_owned),
                    branch.map(str::to_owned),
                ],
            )
            .await?;
            let products_sql =
                rows_statement(&numbered(SQL_PRODUCTS_CHOICES), "__initial_choice_products");
            let products = rows(connection, &products_sql, &[opt(company)]).await?;
            let nodes_sql = rows_statement(&numbered(SQL_ORG_NODES), "__initial_org_nodes");
            let nodes = rows(connection, &nodes_sql, &[opt(company)]).await?;
            Ok(InitialChoices {
                warehouses,
                products,
                nodes,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn hash(value: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(value.as_bytes());
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[test]
    fn owner_sql_is_the_byte_identical_retained_statement() {
        // Oracle: SHA-256 of the exact SQL text in the Commerce,
        // Finance and Organization owner registries.
        assert_eq!(
            hash(SQL_GOODS),
            "27dbdecfd99ca41b312ef2a880498086c27120ae75002ebee84dc6092849c7aa"
        );
        assert_eq!(
            hash(SQL_WAREHOUSES_CHOICES),
            "d3958291948e2955d70e1cd5f42ea24490fe3a5e1fdfffb9f0bc016d273c115f"
        );
        assert_eq!(
            hash(SQL_PRODUCTS_CHOICES),
            "9f7f17f9a4e004ad60a665eddaafa85c3ad159d6f1ee3c7cdba9a8579e4b9bb3"
        );
        assert_eq!(
            hash(SQL_WAREHOUSE_ACTIVE),
            "1b45871c7a70b331960a57f87b897398248966ec2f3a6e6afbaf5e03f9d36af5"
        );
        assert_eq!(
            hash(SQL_PRODUCT_ACTIVE),
            "e73c8a8e58ee3ceab81af2d8d4209b434e6af2440f479219555b5b1b7c3e6daa"
        );
        assert_eq!(
            hash(SQL_VARIANCE_CONFIG),
            "69211f115612c74c4e4959b73f779a1f542f8e0d84259779c7f675958b2de654"
        );
        assert_eq!(
            hash(SQL_OPEN_PERIODS),
            "219f41870b52e72f69efb4eaed82d21b82ed2e8b10f7e7691103533c75217ebe"
        );
        assert_eq!(
            hash(SQL_FINANCE_IMAGE),
            "43ebce47dd0e65f5acb3c557b4ec77f370da7fbfc586a1d7e2b13f86d3b9c6d9"
        );
        assert_eq!(
            hash(SQL_ORG_NODES),
            "884e6239956ea25739936acc37fdee49c341f7dfa062478905c548507826a501"
        );
        assert_eq!(
            hash(SQL_MFG_GOODS),
            "04b0c75141da3598a5c33b943f4cc2100a5af1ca9e5d83c7ce9296de73d71669"
        );
        assert_eq!(
            hash(SQL_MFG_STOCK_HISTORY),
            "f0c4bf5922861bd1152a965183c89f9175125d30af2eab2c3c600ebd02c289cf"
        );
    }

    #[test]
    fn retained_bind_counts_are_pinned() {
        // Binds: goods [company]; choices warehouses [company,branch,branch],
        // products [company]; warehouse [warehouse,company,branch,branch];
        // product [product,company]; variance [company]; periods
        // [company,date,date]; image [date,date,inv,var,chart,company];
        // nodes [company].
        assert_eq!(SQL_GOODS.matches('?').count(), 1);
        assert_eq!(SQL_WAREHOUSES_CHOICES.matches('?').count(), 3);
        assert_eq!(SQL_PRODUCTS_CHOICES.matches('?').count(), 1);
        assert_eq!(SQL_WAREHOUSE_ACTIVE.matches('?').count(), 4);
        assert_eq!(SQL_PRODUCT_ACTIVE.matches('?').count(), 2);
        assert_eq!(SQL_VARIANCE_CONFIG.matches('?').count(), 1);
        assert_eq!(SQL_OPEN_PERIODS.matches('?').count(), 3);
        assert_eq!(SQL_FINANCE_IMAGE.matches('?').count(), 6);
        assert_eq!(SQL_ORG_NODES.matches('?').count(), 1);
        assert_eq!(SQL_MFG_GOODS.matches('?').count(), 1);
        // History binds are $1/$2/$3 (3 binds, each in both arms).
        assert!(!SQL_MFG_STOCK_HISTORY.contains('?'));
        assert_eq!(SQL_MFG_STOCK_HISTORY.matches("$1").count(), 2);
        assert_eq!(SQL_MFG_STOCK_HISTORY.matches("$2").count(), 2);
        assert_eq!(SQL_MFG_STOCK_HISTORY.matches("$3").count(), 2);
        assert_eq!(RD_STOCK_HISTORY_EXISTS, "inventory_rd_stock_history_exists");
    }

    #[test]
    fn statements_number_placeholders_in_bind_order() {
        let goods = numbered(SQL_GOODS);
        assert!(goods.contains("s.company_id=$1"));
        let mfg_goods = numbered(SQL_MFG_GOODS);
        assert!(mfg_goods.contains("s.company_id=$1"));
        assert!(!mfg_goods.contains('?'));
        assert!(!goods.contains('?'));
        let image = numbered(SQL_FINANCE_IMAGE);
        assert!(image.contains("p.start_date<=$1 AND p.end_date>=$2"));
        assert!(image.contains("i.id=$3"));
        assert!(image.contains("a.id=$4"));
        assert!(image.contains("c.id=$5 AND c.company_id=$6"));
        assert!(!image.contains('?'));
    }

    #[test]
    fn fallback_image_matches_retained_json() {
        let periods = vec![serde_json::json!({"id": "period-1"})];
        assert_eq!(fallback_image(&periods), "[null,[{\"id\":\"period-1\"}]]");
        assert_eq!(fallback_image(&[]), "[null,[]]");
    }

    #[test]
    fn pg_port_constructs_and_satisfies_its_trait() {
        fn source_port<T: InitialPhysicalSourcePort>() {}
        source_port::<PgInitialPhysicalSourcePort>();
        assert_eq!(
            PgInitialPhysicalSourcePort::default(),
            PgInitialPhysicalSourcePort::new()
        );
    }
}
