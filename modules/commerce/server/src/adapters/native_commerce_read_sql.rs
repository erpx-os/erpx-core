//! Owner-owned caller-unit read plans for Commerce. Generated from the retired
//! TypeScript SELECT literals with the exact positional payloads; the mounted
//! `commerce/command-plan` route resolves the allow-listed kind here and returns
//! the statement for the caller to prepare and execute on its own open unit.
//!
//! This family covers small owner-local Commerce master/setup and source-image
//! reads on `commerce_warehouses`, `commerce_products`, `commerce_settings` and
//! `commerce_orders`. Reads carry no receipt/audit/
//! outbox ledger: the caller executes them on the same unit as the surrounding
//! command. No SQL is ever accepted from the wire and no TypeScript SQL remains
//! for these kinds.

use erpx_platform_shared_server::public::{CompanyId, RecordId};
use sqlx::PgConnection;

/// A planned owner read. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal bound and `bind_count` the number
/// of positional arguments the caller must send.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeCommerceReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Native successor of the TypeScript `pmsRolloutCommerceFacts.inventory`
/// active-warehouse existence read. The caller binds `[company_id]`.
pub const RD_PMS_WAREHOUSE_ACTIVE: &str = "commerce_rd_pms_warehouse_active";
const SQL_PMS_WAREHOUSE_ACTIVE: &str =
    "SELECT 1 FROM commerce_warehouses WHERE company_id=? AND status='active' LIMIT 1";
const READ_PMS_WAREHOUSE_ACTIVE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PMS_WAREHOUSE_ACTIVE,
    sql: SQL_PMS_WAREHOUSE_ACTIVE,
    bind_count: 1,
};

/// Native successor of the TypeScript `pmsRolloutCommerceFacts.commerce`
/// settings existence read. The caller binds `[company_id]`.
pub const RD_PMS_SETTINGS_EXISTS: &str = "commerce_rd_pms_settings_exists";
const SQL_PMS_SETTINGS_EXISTS: &str = "SELECT 1 FROM commerce_settings WHERE company_id=?";
const READ_PMS_SETTINGS_EXISTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PMS_SETTINGS_EXISTS,
    sql: SQL_PMS_SETTINGS_EXISTS,
    bind_count: 1,
};

/// Native successor of the TypeScript `salesEditorOptions` active-product
/// options read. The caller binds `[company_id]`.
pub const RD_SALES_EDITOR_PRODUCTS: &str = "commerce_rd_sales_editor_products";
const SQL_SALES_EDITOR_PRODUCTS: &str = "SELECT id,sku,name,status,item_type,price_minor,tax_bps FROM commerce_products WHERE company_id=? AND status='active' ORDER BY sku";
const READ_SALES_EDITOR_PRODUCTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_EDITOR_PRODUCTS,
    sql: SQL_SALES_EDITOR_PRODUCTS,
    bind_count: 1,
};

/// Native successor of the TypeScript `salesEditorOptions` active-warehouse
/// options read. The caller binds `[company_id, branch_id, branch_id]`.
pub const RD_SALES_EDITOR_WAREHOUSES: &str = "commerce_rd_sales_editor_warehouses";
const SQL_SALES_EDITOR_WAREHOUSES: &str = "SELECT id,name,status FROM commerce_warehouses WHERE company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?) ORDER BY name";
const READ_SALES_EDITOR_WAREHOUSES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_EDITOR_WAREHOUSES,
    sql: SQL_SALES_EDITOR_WAREHOUSES,
    bind_count: 3,
};

/// Native successor of the TypeScript `posStartupMasterChoices` warehouse
/// options read. The caller binds `[company_id, branch_id, branch_id]`.
pub const RD_POS_STARTUP_WAREHOUSES: &str = "commerce_rd_pos_startup_warehouses";
const SQL_POS_STARTUP_WAREHOUSES: &str = "SELECT id,branch_id,code,name,status,version FROM commerce_warehouses WHERE company_id=? AND (?::text IS NULL OR branch_id=?) ORDER BY id";
const READ_POS_STARTUP_WAREHOUSES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POS_STARTUP_WAREHOUSES,
    sql: SQL_POS_STARTUP_WAREHOUSES,
    bind_count: 3,
};

/// Native successor of the TypeScript `posStartupMasterChoices` product
/// options read. The caller binds `[company_id]`.
pub const RD_POS_STARTUP_PRODUCTS: &str = "commerce_rd_pos_startup_products";
const SQL_POS_STARTUP_PRODUCTS: &str = "SELECT id,sku,name,item_type,tracking_mode,unit,price_minor,tax_bps,status,version FROM commerce_products WHERE company_id=? ORDER BY id";
const READ_POS_STARTUP_PRODUCTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POS_STARTUP_PRODUCTS,
    sql: SQL_POS_STARTUP_PRODUCTS,
    bind_count: 1,
};

/// Native successor of the TypeScript `COMMERCE_SETTINGS_BY_COMPANY_SQL`
/// settings read. The caller binds `[company_id]`.
pub const RD_SETTINGS_BY_COMPANY: &str = "commerce_rd_settings_by_company";
const SQL_SETTINGS_BY_COMPANY: &str = "SELECT * FROM commerce_settings WHERE company_id=?";
const READ_SETTINGS_BY_COMPANY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SETTINGS_BY_COMPANY,
    sql: SQL_SETTINGS_BY_COMPANY,
    bind_count: 1,
};

/// Native successor of the TypeScript `COMMERCE_CURRENCY_BY_COMPANY_SQL`
/// currency read. The caller binds `[company_id]`.
pub const RD_CURRENCY_BY_COMPANY: &str = "commerce_rd_currency_by_company";
const SQL_CURRENCY_BY_COMPANY: &str = "SELECT currency FROM commerce_settings WHERE company_id=?";
const READ_CURRENCY_BY_COMPANY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_CURRENCY_BY_COMPANY,
    sql: SQL_CURRENCY_BY_COMPANY,
    bind_count: 1,
};

/// Native successor of the TypeScript `COMMERCE_POSTING_MAPPING_STATE_SQL`
/// 11-column Commerce→posting mapping state read. The caller binds `[company_id]`.
pub const RD_POSTING_MAPPING_STATE: &str = "commerce_rd_posting_mapping_state";
const SQL_POSTING_MAPPING_STATE: &str = "SELECT chart_id \"chartId\",currency,receivable_account_id \"receivableAccountId\",payable_account_id \"payableAccountId\",revenue_account_id \"revenueAccountId\",inventory_account_id \"inventoryAccountId\",clearing_account_id \"clearingAccountId\",cogs_account_id \"cogsAccountId\",input_tax_account_id \"inputTaxAccountId\",output_tax_account_id \"outputTaxAccountId\",cash_account_id \"cashAccountId\" FROM commerce_settings WHERE company_id=?";
const READ_POSTING_MAPPING_STATE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POSTING_MAPPING_STATE,
    sql: SQL_POSTING_MAPPING_STATE,
    bind_count: 1,
};

/// Native successor of the TypeScript product page-row read. The caller binds
/// `[company_id]`.
pub const RD_PRODUCT_PAGE_ROWS: &str = "commerce_rd_product_page_rows";
const SQL_PRODUCT_PAGE_ROWS: &str =
    "SELECT *,sku AS page_key FROM commerce_products WHERE company_id=?";
const READ_PRODUCT_PAGE_ROWS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCT_PAGE_ROWS,
    sql: SQL_PRODUCT_PAGE_ROWS,
    bind_count: 1,
};

/// Native successor of the TypeScript product master-row read. The caller
/// binds `[company_id]`.
pub const RD_PRODUCT_MASTER_ROWS: &str = "commerce_rd_product_master_rows";
const SQL_PRODUCT_MASTER_ROWS: &str =
    "SELECT * FROM commerce_products WHERE company_id=? ORDER BY sku";
const READ_PRODUCT_MASTER_ROWS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCT_MASTER_ROWS,
    sql: SQL_PRODUCT_MASTER_ROWS,
    bind_count: 1,
};

/// Native successor of the TypeScript active-product read. The caller binds
/// `[record_id, company_id]`.
pub const RD_PRODUCT_ACTIVE: &str = "commerce_rd_product_active";
const SQL_PRODUCT_ACTIVE: &str =
    "SELECT * FROM commerce_products WHERE id=? AND company_id=? AND status='active'";
const READ_PRODUCT_ACTIVE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCT_ACTIVE,
    sql: SQL_PRODUCT_ACTIVE,
    bind_count: 2,
};

/// Native successor of the TypeScript active-product options read. The caller
/// binds `[company_id]`.
pub const RD_PRODUCT_ACTIVE_OPTIONS: &str = "commerce_rd_product_active_options";
const SQL_PRODUCT_ACTIVE_OPTIONS: &str =
    "SELECT id,name FROM commerce_products WHERE company_id=? AND status='active' ORDER BY name";
const READ_PRODUCT_ACTIVE_OPTIONS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCT_ACTIVE_OPTIONS,
    sql: SQL_PRODUCT_ACTIVE_OPTIONS,
    bind_count: 1,
};

/// Native successor of the TypeScript product master-detail read. The caller
/// binds `[record_id, company_id]`.
pub const RD_PRODUCT_MASTER_DETAIL: &str = "commerce_rd_product_master_detail";
const SQL_PRODUCT_MASTER_DETAIL: &str =
    "SELECT * FROM commerce_products WHERE id=? AND company_id=?";
const READ_PRODUCT_MASTER_DETAIL: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCT_MASTER_DETAIL,
    sql: SQL_PRODUCT_MASTER_DETAIL,
    bind_count: 2,
};

/// Native successor of the TypeScript product point read. The caller binds
/// `[record_id, company_id]`.
pub const RD_PRODUCT_POINT: &str = "commerce_rd_product_point";
const SQL_PRODUCT_POINT: &str =
    "SELECT id FROM commerce_products WHERE id=? AND company_id=? AND status='active'";
const READ_PRODUCT_POINT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCT_POINT,
    sql: SQL_PRODUCT_POINT,
    bind_count: 2,
};

/// Native successor of the r28 stock-products selector shared by the Inventory
/// initial-count master choices. The caller binds `[company_id]`.
pub const RD_COUNT_ACTIVE_STOCK_PRODUCTS: &str = "commerce_rd_count_active_stock_products";
const SQL_COUNT_ACTIVE_STOCK_PRODUCTS: &str = "SELECT id,sku,name,unit,tracking_mode FROM commerce_products WHERE company_id=? AND status='active' AND item_type='stock' ORDER BY sku,id";
const READ_COUNT_ACTIVE_STOCK_PRODUCTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_COUNT_ACTIVE_STOCK_PRODUCTS,
    sql: SQL_COUNT_ACTIVE_STOCK_PRODUCTS,
    bind_count: 1,
};

/// Native successor of the r28 active-products selector used by the Inventory
/// count-source `activeProducts` reader. The caller binds `[company_id]`.
pub const RD_COUNT_ACTIVE_PRODUCTS: &str = "commerce_rd_count_active_products";
const SQL_COUNT_ACTIVE_PRODUCTS: &str = "SELECT id,sku,name,unit,tracking_mode FROM commerce_products WHERE company_id=? AND status='active' ORDER BY sku";
const READ_COUNT_ACTIVE_PRODUCTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_COUNT_ACTIVE_PRODUCTS,
    sql: SQL_COUNT_ACTIVE_PRODUCTS,
    bind_count: 1,
};

/// Native successor of the TypeScript `commercePages.warehouses` page-row read.
/// The caller binds `[company_id, branch_id, branch_id]`; the two branch
/// positions stay distinct and carry the caller's values verbatim.
pub const RD_WAREHOUSE_PAGE_ROWS: &str = "commerce_rd_warehouse_page_rows";
const SQL_WAREHOUSE_PAGE_ROWS: &str = "SELECT *,name AS page_key FROM commerce_warehouses WHERE company_id=? AND (?::text IS NULL OR branch_id=?)";
const READ_WAREHOUSE_PAGE_ROWS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_WAREHOUSE_PAGE_ROWS,
    sql: SQL_WAREHOUSE_PAGE_ROWS,
    bind_count: 3,
};

/// Native successor of the TypeScript `unit.readCommerceWarehouses1` read. The
/// caller binds `[company_id, branch_id, branch_id]` with both branch positions
/// preserved.
pub const RD_WAREHOUSE_MASTER_ROWS: &str = "commerce_rd_warehouse_master_rows";
const SQL_WAREHOUSE_MASTER_ROWS: &str = "SELECT * FROM commerce_warehouses WHERE company_id=? AND (?::text IS NULL OR branch_id=?) ORDER BY name";
const READ_WAREHOUSE_MASTER_ROWS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_WAREHOUSE_MASTER_ROWS,
    sql: SQL_WAREHOUSE_MASTER_ROWS,
    bind_count: 3,
};

/// Native successor of the TypeScript `COMMERCE_WAREHOUSE_ACTIVE_SQL` read. The
/// caller binds `[record_id, company_id, branch_id, branch_id]`.
pub const RD_WAREHOUSE_ACTIVE: &str = "commerce_rd_warehouse_active";
const SQL_WAREHOUSE_ACTIVE: &str = "SELECT * FROM commerce_warehouses WHERE id=? AND company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?)";
const READ_WAREHOUSE_ACTIVE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_WAREHOUSE_ACTIVE,
    sql: SQL_WAREHOUSE_ACTIVE,
    bind_count: 4,
};

/// Native successor of the TypeScript `COMMERCE_ACTIVE_WAREHOUSES_SQL` read.
/// The caller binds `[company_id, branch_id, branch_id]`.
pub const RD_WAREHOUSES_ACTIVE: &str = "commerce_rd_warehouses_active";
const SQL_WAREHOUSES_ACTIVE: &str = "SELECT id,name,branch_id FROM commerce_warehouses WHERE company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?) ORDER BY name";
const READ_WAREHOUSES_ACTIVE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_WAREHOUSES_ACTIVE,
    sql: SQL_WAREHOUSES_ACTIVE,
    bind_count: 3,
};

/// Native successor of the TypeScript `COMMERCE_WAREHOUSE_BRANCH_ACTIVE_SQL`
/// read. The caller binds `[company_id, branch_id]`.
pub const RD_WAREHOUSE_BRANCH_ACTIVE: &str = "commerce_rd_warehouse_branch_active";
const SQL_WAREHOUSE_BRANCH_ACTIVE: &str = "SELECT id,name FROM commerce_warehouses WHERE company_id=? AND branch_id=? AND status='active'";
const READ_WAREHOUSE_BRANCH_ACTIVE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_WAREHOUSE_BRANCH_ACTIVE,
    sql: SQL_WAREHOUSE_BRANCH_ACTIVE,
    bind_count: 2,
};

/// Native successor of the TypeScript `pmsHospitalitySetupCommerceFacts.commerce`
/// settings+chart read (retire.commerce.hospitality-setup-facts). The finance
/// charts projection is embedded byte-for-byte from the retired render. The
/// caller binds `[company_id]`.
pub const RD_HOSPITALITY_SETUP_COMMERCE: &str = "commerce_rd_hospitality_setup_commerce";
const SQL_HOSPITALITY_SETUP_COMMERCE: &str = "SELECT s.currency,s.chart_id,c.base_currency chart_currency,c.status chart_status FROM commerce_settings s LEFT JOIN (SELECT \"id\",\"company_id\",\"name\",\"base_currency\",\"accounting_basis\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM finance_charts) c ON c.id=s.chart_id AND c.company_id=s.company_id WHERE s.company_id=?";
const READ_HOSPITALITY_SETUP_COMMERCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_HOSPITALITY_SETUP_COMMERCE,
    sql: SQL_HOSPITALITY_SETUP_COMMERCE,
    bind_count: 1,
};

/// Native successor of the TypeScript `pmsHospitalitySetupCommerceFacts.products`
/// active-catalog read. The POS catalog projection is embedded byte-for-byte
/// from the retired render. The caller binds `[company_id]`.
pub const RD_HOSPITALITY_SETUP_PRODUCTS: &str = "commerce_rd_hospitality_setup_products";
const SQL_HOSPITALITY_SETUP_PRODUCTS: &str = "SELECT p.id,p.name,p.sku,p.unit,p.price_minor,p.tax_bps,p.version,c.kind,c.station,c.recipe_json,COALESCE(c.version,0) catalog_version FROM commerce_products p LEFT JOIN (SELECT \"product_id\",\"company_id\",\"barcode\",\"category\",\"kind\",\"station\",\"recipe_json\",\"modifiers_json\",\"tax_inclusive\",\"version\",\"enabled\",\"image_id\" FROM pos_catalog) c ON c.product_id=p.id WHERE p.company_id=? AND p.status='active' ORDER BY p.name";
const READ_HOSPITALITY_SETUP_PRODUCTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_HOSPITALITY_SETUP_PRODUCTS,
    sql: SQL_HOSPITALITY_SETUP_PRODUCTS,
    bind_count: 1,
};

/// Native successor of the TypeScript `pmsHospitalitySetupCommerceFacts.stock`
/// positive-stock count read. The inventory stock projection is embedded
/// byte-for-byte from the retired render. The caller binds
/// `[company_id, branch_id]`.
pub const RD_HOSPITALITY_SETUP_STOCK: &str = "commerce_rd_hospitality_setup_stock";
const SQL_HOSPITALITY_SETUP_STOCK: &str = "SELECT COUNT(*) n FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=? AND w.branch_id=? AND s.quantity_milli>0";
const READ_HOSPITALITY_SETUP_STOCK: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_HOSPITALITY_SETUP_STOCK,
    sql: SQL_HOSPITALITY_SETUP_STOCK,
    bind_count: 2,
};

/// Native successor of the TypeScript `posCoreCommerceFacts.readCommerceProducts3`
/// register-catalog product point read. Both POS projections are embedded
/// byte-for-byte from the retired render. The caller binds
/// `[register_id, product_id, company_id]`.
pub const RD_POS_CORE_CATALOG_PRODUCT: &str = "commerce_rd_pos_core_catalog_product";
const SQL_POS_CORE_CATALOG_PRODUCT: &str = "SELECT p.*,c.kind,c.station,c.recipe_json,c.modifiers_json,c.tax_inclusive,c.version catalog_version FROM commerce_products p JOIN (SELECT \"product_id\",\"company_id\",\"barcode\",\"category\",\"kind\",\"station\",\"recipe_json\",\"modifiers_json\",\"tax_inclusive\",\"version\",\"enabled\",\"image_id\" FROM pos_catalog) c ON c.product_id=p.id AND c.company_id=p.company_id AND c.enabled=true JOIN (SELECT \"register_id\",\"product_id\",\"enabled\" FROM pos_register_catalog) rc ON rc.product_id=c.product_id AND rc.register_id=? AND rc.enabled=true WHERE p.id=? AND p.company_id=? AND p.status='active'";
const READ_POS_CORE_CATALOG_PRODUCT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POS_CORE_CATALOG_PRODUCT,
    sql: SQL_POS_CORE_CATALOG_PRODUCT,
    bind_count: 3,
};

/// Native successor of the r27 expense posting-setup settings-image read. The
/// caller binds `[company_id]`; the `s` alias is part of the retired literal.
pub const RD_EXPENSE_SETTINGS_IMAGE: &str = "commerce_rd_expense_settings_image";
const SQL_EXPENSE_SETTINGS_IMAGE: &str =
    "SELECT to_jsonb(s)::text image FROM commerce_settings s WHERE s.company_id=?";
const READ_EXPENSE_SETTINGS_IMAGE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_EXPENSE_SETTINGS_IMAGE,
    sql: SQL_EXPENSE_SETTINGS_IMAGE,
    bind_count: 1,
};

/// Native successor of the r27 existing Manufacturing posting-setup settings
/// image read. The caller binds `[company_id]`; the unaliased predicate stays
/// byte-for-byte.
pub const RD_MFG_EXISTING_SETTINGS_IMAGE: &str = "commerce_rd_mfg_existing_settings_image";
const SQL_MFG_EXISTING_SETTINGS_IMAGE: &str =
    "SELECT to_jsonb(s)::text image FROM commerce_settings s WHERE company_id=?";
const READ_MFG_EXISTING_SETTINGS_IMAGE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_MFG_EXISTING_SETTINGS_IMAGE,
    sql: SQL_MFG_EXISTING_SETTINGS_IMAGE,
    bind_count: 1,
};

/// Native successor of the r30 Expense receipt-image read. The caller binds
/// `[command_id, operation, actor_id, record_id, company_id]` in wire order;
/// the `r` alias and every predicate stay byte-for-byte.
pub const RD_EXPENSE_RECEIPT_IMAGE: &str = "commerce_rd_expense_receipt_image";
const SQL_EXPENSE_RECEIPT_IMAGE: &str = "SELECT to_jsonb(r)::text image FROM command_receipts r WHERE r.command_id=? AND r.operation=? AND r.actor_id=? AND r.record_id=? AND r.authority_json::jsonb->>'companyId'=?";
const READ_EXPENSE_RECEIPT_IMAGE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_EXPENSE_RECEIPT_IMAGE,
    sql: SQL_EXPENSE_RECEIPT_IMAGE,
    bind_count: 5,
};

/// Native successor of the Expense command-id receipt image guard. The caller
/// binds `[command_id]`; the short `r.command_id=?` predicate stays byte-for-byte.
pub const RD_EXPENSE_RECEIPT_SOURCE_IMAGE: &str = "commerce_rd_expense_receipt_source_image";
const SQL_EXPENSE_RECEIPT_SOURCE_IMAGE: &str =
    "SELECT to_jsonb(r)::text image FROM command_receipts r WHERE r.command_id=? AND (r.authority_json::jsonb->>'companyId'=? OR (r.authority_json::jsonb->>'companyId' IS NULL AND r.actor_id=?))";
const READ_EXPENSE_RECEIPT_SOURCE_IMAGE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXPENSE_RECEIPT_SOURCE_IMAGE,
        sql: SQL_EXPENSE_RECEIPT_SOURCE_IMAGE,
        bind_count: 3,
    };

/// Native successor of the r30 existing Manufacturing receipt-image read. The
/// caller binds `[operation, record_id, company_id, command_id, command_id]`;
/// the nullable command predicate and ordering stay byte-for-byte.
pub const RD_MFG_EXISTING_RECEIPT_IMAGE: &str = "commerce_rd_mfg_existing_receipt_image";
const SQL_MFG_EXISTING_RECEIPT_IMAGE: &str = "SELECT to_jsonb(r)::text image FROM command_receipts r WHERE r.operation=? AND r.record_id=? AND r.authority_json::jsonb->>'companyId'=? AND (?::text IS NULL OR r.command_id=?) ORDER BY r.created_at,r.command_id LIMIT 1";
const READ_MFG_EXISTING_RECEIPT_IMAGE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_MFG_EXISTING_RECEIPT_IMAGE,
    sql: SQL_MFG_EXISTING_RECEIPT_IMAGE,
    bind_count: 5,
};

/// Native successor of the r26 Support attachment source-image read. The
/// caller binds `[id, company_id]`; the two predicates stay in wire order.
pub const RD_SUPPORT_ORDER_SOURCE_IMAGE: &str = "commerce_rd_support_order_source_image";
macro_rules! support_order_source_image_sql {
    ($id:literal, $company:literal) => {
        concat!(
            "SELECT to_jsonb(source)::text image FROM commerce_orders source WHERE source.id=",
            $id,
            " AND source.company_id=",
            $company
        )
    };
}
const SQL_SUPPORT_ORDER_SOURCE_IMAGE: &str = support_order_source_image_sql!("?", "?");
const READ_SUPPORT_ORDER_SOURCE_IMAGE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SUPPORT_ORDER_SOURCE_IMAGE,
    sql: SQL_SUPPORT_ORDER_SOURCE_IMAGE,
    bind_count: 2,
};

/// Fence writes to Commerce order sources before the caller's first snapshot.
/// The caller rolls back and retries the read unit if this lock is unavailable.
pub async fn lock_support_order_attachment_sources(
    connection: &mut PgConnection,
) -> Result<(), sqlx::Error> {
    sqlx::query("LOCK TABLE commerce_orders IN SHARE ROW EXCLUSIVE MODE NOWAIT")
        .execute(connection)
        .await?;
    Ok(())
}

/// Read the actual same-company order image within the caller's leased unit.
pub async fn support_order_attachment_source_image(
    connection: &mut PgConnection,
    company_id: &CompanyId,
    order_id: &RecordId,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(support_order_source_image_sql!("$1", "$2"))
        .bind(order_id.as_str())
        .bind(company_id.as_str())
        .fetch_optional(connection)
        .await
}

/// Native successor of the r26 CRM attachment source-image read. The caller
/// binds `[id, company_id]`; the quote/sale kind predicate stays byte-exact.
pub const RD_CRM_ORDER_SOURCE_IMAGE: &str = "commerce_rd_crm_order_source_image";
const SQL_CRM_ORDER_SOURCE_IMAGE: &str = "SELECT to_jsonb(source)::text image FROM commerce_orders source WHERE source.id=? AND source.company_id=? AND source.kind IN ('quote','sales')";
const READ_CRM_ORDER_SOURCE_IMAGE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_CRM_ORDER_SOURCE_IMAGE,
    sql: SQL_CRM_ORDER_SOURCE_IMAGE,
    bind_count: 2,
};

/// Native authority for the CRM order-source fragment
/// (retire.commerce.next-read-family-27): byte-exact successor of the retired
/// TypeScript `crmCommerceOrderSources` literal. Cross-owner CRM witnesses
/// embed this exact text in composite statements, so it stays on the
/// validated zero-bind fragment channel; no standalone binds.
pub const RD_CRM_ORDER_SOURCES: &str = "commerce_rd_crm_order_sources";
const SQL_CRM_ORDER_SOURCES: &str = "SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders";
const READ_CRM_ORDER_SOURCES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_CRM_ORDER_SOURCES,
    sql: SQL_CRM_ORDER_SOURCES,
    bind_count: 0,
};

/// Native authority for the r25 Sales settlement-line source fragment. This is
/// the exact text the Sales package witness embeds in its composite statement;
/// it carries no standalone bind or company scope of its own.
pub const RD_SALES_SETTLEMENT_LINES: &str = "commerce_rd_sales_settlement_lines";
const SQL_SALES_SETTLEMENT_LINES: &str = "SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')";
const READ_SALES_SETTLEMENT_LINES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_SETTLEMENT_LINES,
    sql: SQL_SALES_SETTLEMENT_LINES,
    bind_count: 0,
};

/// Native authority for the r25 Supply settlement-line source fragment. The
/// unaliased purchase predicate is kept byte-for-byte; no standalone binds.
pub const RD_SUPPLY_SETTLEMENT_LINES: &str = "commerce_rd_supply_settlement_lines";
const SQL_SUPPLY_SETTLEMENT_LINES: &str = "SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind='purchase'";
const READ_SUPPLY_SETTLEMENT_LINES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SUPPLY_SETTLEMENT_LINES,
    sql: SQL_SUPPLY_SETTLEMENT_LINES,
    bind_count: 0,
};

/// Native authority for the Sales package settlement source fragments
/// (formerly the sync `salesCommerceSettlementSources` map). Cross-owner
/// package witnesses embed them in composite statements, so they stay
/// outside `STATEMENTS` on the validated zero-bind fragment channel;
/// TypeScript plans each kind instead of embedding the literal.
pub const RD_SALES_PACKAGE_ORDERS: &str = "commerce_rd_sales_package_orders";
const SQL_SALES_PACKAGE_ORDERS: &str =
    "SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')";
const READ_SALES_PACKAGE_ORDERS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_PACKAGE_ORDERS,
    sql: SQL_SALES_PACKAGE_ORDERS,
    bind_count: 0,
};
pub const RD_SALES_PACKAGE_DELIVERIES: &str = "commerce_rd_sales_package_deliveries";
const SQL_SALES_PACKAGE_DELIVERIES: &str = "SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales'";
const READ_SALES_PACKAGE_DELIVERIES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_PACKAGE_DELIVERIES,
    sql: SQL_SALES_PACKAGE_DELIVERIES,
    bind_count: 0,
};
pub const RD_SALES_PACKAGE_DELIVERY_LINES: &str = "commerce_rd_sales_package_delivery_lines";
const SQL_SALES_PACKAGE_DELIVERY_LINES: &str = "SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales'";
const READ_SALES_PACKAGE_DELIVERY_LINES: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SALES_PACKAGE_DELIVERY_LINES,
        sql: SQL_SALES_PACKAGE_DELIVERY_LINES,
        bind_count: 0,
    };
pub const RD_SALES_PACKAGE_RETURNS: &str = "commerce_rd_sales_package_returns";
const SQL_SALES_PACKAGE_RETURNS: &str = "SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales'";
const READ_SALES_PACKAGE_RETURNS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_PACKAGE_RETURNS,
    sql: SQL_SALES_PACKAGE_RETURNS,
    bind_count: 0,
};
pub const RD_SALES_PACKAGE_RETURN_LINES: &str = "commerce_rd_sales_package_return_lines";
const SQL_SALES_PACKAGE_RETURN_LINES: &str = "SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales'";
const READ_SALES_PACKAGE_RETURN_LINES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_PACKAGE_RETURN_LINES,
    sql: SQL_SALES_PACKAGE_RETURN_LINES,
    bind_count: 0,
};
pub const RD_SALES_PACKAGE_RETURN_LOTS: &str = "commerce_rd_sales_package_return_lots";
const SQL_SALES_PACKAGE_RETURN_LOTS: &str = "SELECT allocation.* FROM commerce_return_lot_allocations allocation JOIN commerce_return_lines line ON line.id=allocation.return_line_id JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales'";
const READ_SALES_PACKAGE_RETURN_LOTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_PACKAGE_RETURN_LOTS,
    sql: SQL_SALES_PACKAGE_RETURN_LOTS,
    bind_count: 0,
};
pub const RD_SALES_PACKAGE_GOODS_VALUATIONS: &str = "commerce_rd_sales_package_goods_valuations";
const SQL_SALES_PACKAGE_GOODS_VALUATIONS: &str = "SELECT valuation.*,parent.company_id source_company FROM commerce_goods_valuations valuation JOIN commerce_fulfillments delivery ON delivery.id=valuation.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales'";
const READ_SALES_PACKAGE_GOODS_VALUATIONS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SALES_PACKAGE_GOODS_VALUATIONS,
        sql: SQL_SALES_PACKAGE_GOODS_VALUATIONS,
        bind_count: 0,
    };
pub const RD_SALES_PACKAGE_INVOICE_CARRYING: &str = "commerce_rd_sales_package_invoice_carrying";
const SQL_SALES_PACKAGE_INVOICE_CARRYING: &str = "SELECT carrying.*,parent.company_id source_company FROM commerce_invoice_goods_carrying carrying JOIN commerce_fulfillments delivery ON delivery.invoice_id=carrying.invoice_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales'";
const READ_SALES_PACKAGE_INVOICE_CARRYING: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SALES_PACKAGE_INVOICE_CARRYING,
        sql: SQL_SALES_PACKAGE_INVOICE_CARRYING,
        bind_count: 0,
    };
pub const RD_SALES_PACKAGE_WAREHOUSES: &str = "commerce_rd_sales_package_warehouses";
const SQL_SALES_PACKAGE_WAREHOUSES: &str =
    "SELECT id,company_id,branch_id,status FROM commerce_warehouses";
const READ_SALES_PACKAGE_WAREHOUSES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_PACKAGE_WAREHOUSES,
    sql: SQL_SALES_PACKAGE_WAREHOUSES,
    bind_count: 0,
};
pub const RD_SALES_PACKAGE_PRODUCTS: &str = "commerce_rd_sales_package_products";
const SQL_SALES_PACKAGE_PRODUCTS: &str =
    "SELECT id,company_id,item_type,tracking_mode,status FROM commerce_products";
const READ_SALES_PACKAGE_PRODUCTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_PACKAGE_PRODUCTS,
    sql: SQL_SALES_PACKAGE_PRODUCTS,
    bind_count: 0,
};
pub const RD_SALES_PACKAGE_STOCK: &str = "commerce_rd_sales_package_stock";
const SQL_SALES_PACKAGE_STOCK: &str = "SELECT * FROM commerce_stock";
const READ_SALES_PACKAGE_STOCK: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_PACKAGE_STOCK,
    sql: SQL_SALES_PACKAGE_STOCK,
    bind_count: 0,
};
pub const RD_SALES_PACKAGE_STOCK_MOVES: &str = "commerce_rd_sales_package_stock_moves";
const SQL_SALES_PACKAGE_STOCK_MOVES: &str = "SELECT * FROM commerce_stock_moves";
const READ_SALES_PACKAGE_STOCK_MOVES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_PACKAGE_STOCK_MOVES,
    sql: SQL_SALES_PACKAGE_STOCK_MOVES,
    bind_count: 0,
};
pub const RD_SALES_PACKAGE_RETURN_STOCK_MOVES: &str =
    "commerce_rd_sales_package_return_stock_moves";
const SQL_SALES_PACKAGE_RETURN_STOCK_MOVES: &str = "SELECT * FROM commerce_return_stock_moves";
const READ_SALES_PACKAGE_RETURN_STOCK_MOVES: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SALES_PACKAGE_RETURN_STOCK_MOVES,
        sql: SQL_SALES_PACKAGE_RETURN_STOCK_MOVES,
        bind_count: 0,
    };

/// Native authority for the Supply package settlement source fragments
/// (formerly the sync `supplyCommerceSettlementSources` map). Cross-owner
/// package witnesses embed them in composite statements, so they stay
/// outside `STATEMENTS` on the validated zero-bind fragment channel;
/// TypeScript plans each kind instead of embedding the literal.
pub const RD_SUPPLY_PACKAGE_ORDERS: &str = "commerce_rd_supply_package_orders";
const SQL_SUPPLY_PACKAGE_ORDERS: &str = "SELECT * FROM commerce_orders WHERE kind='purchase'";
const READ_SUPPLY_PACKAGE_ORDERS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SUPPLY_PACKAGE_ORDERS,
    sql: SQL_SUPPLY_PACKAGE_ORDERS,
    bind_count: 0,
};
pub const RD_SUPPLY_PACKAGE_GOODS_VALUATIONS: &str = "commerce_rd_supply_package_goods_valuations";
const SQL_SUPPLY_PACKAGE_GOODS_VALUATIONS: &str = "SELECT * FROM commerce_goods_valuations";
const READ_SUPPLY_PACKAGE_GOODS_VALUATIONS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SUPPLY_PACKAGE_GOODS_VALUATIONS,
        sql: SQL_SUPPLY_PACKAGE_GOODS_VALUATIONS,
        bind_count: 0,
    };
pub const RD_SUPPLY_PACKAGE_INVOICE_CARRYING: &str = "commerce_rd_supply_package_invoice_carrying";
const SQL_SUPPLY_PACKAGE_INVOICE_CARRYING: &str = "SELECT * FROM commerce_invoice_goods_carrying";
const READ_SUPPLY_PACKAGE_INVOICE_CARRYING: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SUPPLY_PACKAGE_INVOICE_CARRYING,
        sql: SQL_SUPPLY_PACKAGE_INVOICE_CARRYING,
        bind_count: 0,
    };
pub const RD_SUPPLY_PACKAGE_RECEIPTS: &str = "commerce_rd_supply_package_receipts";
const SQL_SUPPLY_PACKAGE_RECEIPTS: &str = "SELECT receipt.* FROM commerce_fulfillments receipt JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase'";
const READ_SUPPLY_PACKAGE_RECEIPTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SUPPLY_PACKAGE_RECEIPTS,
    sql: SQL_SUPPLY_PACKAGE_RECEIPTS,
    bind_count: 0,
};
pub const RD_SUPPLY_PACKAGE_RECEIPT_LINES: &str = "commerce_rd_supply_package_receipt_lines";
const SQL_SUPPLY_PACKAGE_RECEIPT_LINES: &str = "SELECT line.* FROM commerce_fulfillment_lines line JOIN commerce_fulfillments receipt ON receipt.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase'";
const READ_SUPPLY_PACKAGE_RECEIPT_LINES: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SUPPLY_PACKAGE_RECEIPT_LINES,
        sql: SQL_SUPPLY_PACKAGE_RECEIPT_LINES,
        bind_count: 0,
    };
pub const RD_SUPPLY_PACKAGE_RETURNS: &str = "commerce_rd_supply_package_returns";
const SQL_SUPPLY_PACKAGE_RETURNS: &str = "SELECT returned.* FROM commerce_returns returned JOIN commerce_orders parent ON parent.id=returned.order_id AND parent.company_id=returned.company_id WHERE parent.kind='purchase' AND returned.kind='supplier_return'";
const READ_SUPPLY_PACKAGE_RETURNS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SUPPLY_PACKAGE_RETURNS,
    sql: SQL_SUPPLY_PACKAGE_RETURNS,
    bind_count: 0,
};
pub const RD_SUPPLY_PACKAGE_RETURN_LINES: &str = "commerce_rd_supply_package_return_lines";
const SQL_SUPPLY_PACKAGE_RETURN_LINES: &str = "SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id JOIN commerce_orders parent ON parent.id=returned.order_id AND parent.company_id=returned.company_id WHERE parent.kind='purchase' AND returned.kind='supplier_return'";
const READ_SUPPLY_PACKAGE_RETURN_LINES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SUPPLY_PACKAGE_RETURN_LINES,
    sql: SQL_SUPPLY_PACKAGE_RETURN_LINES,
    bind_count: 0,
};
pub const RD_SUPPLY_PACKAGE_WAREHOUSES: &str = "commerce_rd_supply_package_warehouses";
const SQL_SUPPLY_PACKAGE_WAREHOUSES: &str =
    "SELECT id,company_id,branch_id,status FROM commerce_warehouses";
const READ_SUPPLY_PACKAGE_WAREHOUSES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SUPPLY_PACKAGE_WAREHOUSES,
    sql: SQL_SUPPLY_PACKAGE_WAREHOUSES,
    bind_count: 0,
};
pub const RD_SUPPLY_PACKAGE_PRODUCTS: &str = "commerce_rd_supply_package_products";
const SQL_SUPPLY_PACKAGE_PRODUCTS: &str =
    "SELECT id,company_id,status,item_type,tracking_mode FROM commerce_products";
const READ_SUPPLY_PACKAGE_PRODUCTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SUPPLY_PACKAGE_PRODUCTS,
    sql: SQL_SUPPLY_PACKAGE_PRODUCTS,
    bind_count: 0,
};

/// Native authority for the Ecommerce-restricted Sales settlement source
/// fragments (successor of the TS composition in
/// `ecommerce-package-sources.ts` + `COMMERCE_SETTLEMENT_BY_ORDER_SQL`).
/// Each kind is the by-order restriction of its Sales package fragment to
/// the ecommerce cart roots, byte-identical to the retired TS render;
/// zero-bind fragment channel, like the package fragments above.
pub const RD_ECOMMERCE_SETTLEMENT_ORDERS: &str = "commerce_rd_ecommerce_settlement_orders";
const SQL_ECOMMERCE_SETTLEMENT_ORDERS: &str = "SELECT native.* FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native WHERE native.id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)";
const READ_ECOMMERCE_SETTLEMENT_ORDERS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_ECOMMERCE_SETTLEMENT_ORDERS,
    sql: SQL_ECOMMERCE_SETTLEMENT_ORDERS,
    bind_count: 0,
};
pub const RD_ECOMMERCE_SETTLEMENT_DELIVERIES: &str = "commerce_rd_ecommerce_settlement_deliveries";
const SQL_ECOMMERCE_SETTLEMENT_DELIVERIES: &str = "SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)";
const READ_ECOMMERCE_SETTLEMENT_DELIVERIES: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ECOMMERCE_SETTLEMENT_DELIVERIES,
        sql: SQL_ECOMMERCE_SETTLEMENT_DELIVERIES,
        bind_count: 0,
    };
pub const RD_ECOMMERCE_SETTLEMENT_DELIVERY_LINES: &str =
    "commerce_rd_ecommerce_settlement_delivery_lines";
const SQL_ECOMMERCE_SETTLEMENT_DELIVERY_LINES: &str = "SELECT native.* FROM (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)";
const READ_ECOMMERCE_SETTLEMENT_DELIVERY_LINES: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ECOMMERCE_SETTLEMENT_DELIVERY_LINES,
        sql: SQL_ECOMMERCE_SETTLEMENT_DELIVERY_LINES,
        bind_count: 0,
    };
pub const RD_ECOMMERCE_SETTLEMENT_RETURNS: &str = "commerce_rd_ecommerce_settlement_returns";
const SQL_ECOMMERCE_SETTLEMENT_RETURNS: &str = "SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)";
const READ_ECOMMERCE_SETTLEMENT_RETURNS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ECOMMERCE_SETTLEMENT_RETURNS,
        sql: SQL_ECOMMERCE_SETTLEMENT_RETURNS,
        bind_count: 0,
    };
pub const RD_ECOMMERCE_SETTLEMENT_RETURN_LINES: &str =
    "commerce_rd_ecommerce_settlement_return_lines";
const SQL_ECOMMERCE_SETTLEMENT_RETURN_LINES: &str = "SELECT native.* FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)";
const READ_ECOMMERCE_SETTLEMENT_RETURN_LINES: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ECOMMERCE_SETTLEMENT_RETURN_LINES,
        sql: SQL_ECOMMERCE_SETTLEMENT_RETURN_LINES,
        bind_count: 0,
    };
pub const RD_ECOMMERCE_SETTLEMENT_RETURN_LOTS: &str =
    "commerce_rd_ecommerce_settlement_return_lots";
const SQL_ECOMMERCE_SETTLEMENT_RETURN_LOTS: &str = "SELECT native.* FROM (SELECT allocation.* FROM commerce_return_lot_allocations allocation JOIN commerce_return_lines line ON line.id=allocation.return_line_id JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_line_id IN (SELECT id FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') line WHERE line.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source))";
const READ_ECOMMERCE_SETTLEMENT_RETURN_LOTS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ECOMMERCE_SETTLEMENT_RETURN_LOTS,
        sql: SQL_ECOMMERCE_SETTLEMENT_RETURN_LOTS,
        bind_count: 0,
    };
pub const RD_ECOMMERCE_SETTLEMENT_GOODS_VALUATIONS: &str =
    "commerce_rd_ecommerce_settlement_goods_valuations";
const SQL_ECOMMERCE_SETTLEMENT_GOODS_VALUATIONS: &str = "SELECT native.* FROM (SELECT valuation.*,parent.company_id source_company FROM commerce_goods_valuations valuation JOIN commerce_fulfillments delivery ON delivery.id=valuation.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.fulfillment_id IN (SELECT id FROM (SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)";
const READ_ECOMMERCE_SETTLEMENT_GOODS_VALUATIONS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ECOMMERCE_SETTLEMENT_GOODS_VALUATIONS,
        sql: SQL_ECOMMERCE_SETTLEMENT_GOODS_VALUATIONS,
        bind_count: 0,
    };
pub const RD_ECOMMERCE_SETTLEMENT_INVOICE_CARRYING: &str =
    "commerce_rd_ecommerce_settlement_invoice_carrying";
const SQL_ECOMMERCE_SETTLEMENT_INVOICE_CARRYING: &str = "SELECT native.* FROM (SELECT carrying.*,parent.company_id source_company FROM commerce_invoice_goods_carrying carrying JOIN commerce_fulfillments delivery ON delivery.invoice_id=carrying.invoice_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.invoice_id IN (SELECT invoice_id FROM (SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)";
const READ_ECOMMERCE_SETTLEMENT_INVOICE_CARRYING: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ECOMMERCE_SETTLEMENT_INVOICE_CARRYING,
        sql: SQL_ECOMMERCE_SETTLEMENT_INVOICE_CARRYING,
        bind_count: 0,
    };

/// Native authority for the four inline Inventory/executive projection
/// fragments in `inventory-executive-owner-projections.ts`. Cross-owner
/// packages embed them in composite statements, so they stay outside the
/// executable command-plan registry until those consumers cut over.
pub const RD_PROJECTION_ORDER_LINES: &str = "commerce_rd_projection_order_lines";
const SQL_PROJECTION_ORDER_LINES: &str = "SELECT \"id\",\"order_id\",\"product_id\",\"description\",\"quantity_milli\",\"fulfilled_milli\",\"price_minor\",\"tax_bps\",\"subtotal_minor\",\"tax_minor\",\"ordinal\",\"list_price_minor\",\"discount_bps\",\"item_type\" FROM commerce_order_lines";
pub const RD_PROJECTION_PRODUCTS: &str = "commerce_rd_projection_products";
const SQL_PROJECTION_PRODUCTS: &str = "SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products";
pub const RD_PROJECTION_RETURN_LINES: &str = "commerce_rd_projection_return_lines";
const SQL_PROJECTION_RETURN_LINES: &str = "SELECT \"id\",\"return_id\",\"fulfillment_line_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"subtotal_minor\",\"tax_minor\",\"ordinal\",\"condition_code\",\"condition_note\",\"quality_due_date\",\"expected_subtotal_minor\" FROM commerce_return_lines";
pub const RD_PROJECTION_RETURN_LOT_ALLOCATIONS: &str =
    "commerce_rd_projection_return_lot_allocations";
const SQL_PROJECTION_RETURN_LOT_ALLOCATIONS: &str = "SELECT \"id\",\"return_line_id\",\"fulfillment_allocation_id\",\"lot_id\",\"quantity_milli\",\"value_minor\",\"snapshot_quantity_milli\",\"snapshot_value_minor\",\"snapshot_version\" FROM commerce_return_lot_allocations";

const READ_PROJECTION_ORDER_LINES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PROJECTION_ORDER_LINES,
    sql: SQL_PROJECTION_ORDER_LINES,
    bind_count: 0,
};
const READ_PROJECTION_PRODUCTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PROJECTION_PRODUCTS,
    sql: SQL_PROJECTION_PRODUCTS,
    bind_count: 0,
};
const READ_PROJECTION_RETURN_LINES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PROJECTION_RETURN_LINES,
    sql: SQL_PROJECTION_RETURN_LINES,
    bind_count: 0,
};
const READ_PROJECTION_RETURN_LOT_ALLOCATIONS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_PROJECTION_RETURN_LOT_ALLOCATIONS,
        sql: SQL_PROJECTION_RETURN_LOT_ALLOCATIONS,
        bind_count: 0,
    };

/// Native authority for the Commerce finance-record source fragments
/// (retire.commerce.next-read-family-21): the exact texts the retired
/// TypeScript sources builder rendered for the Finance document
/// consumer, byte-for-byte, probes included. Zero binds; resolved on the
/// validated fragment channel outside the standalone-read registry.
pub const RD_FINANCE_RECORD_SALES_INVOICE: &str = "commerce_rd_finance_record_sales_invoice";
const SQL_FINANCE_RECORD_SALES_INVOICE: &str = r#"SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='receivable' WHERE o.kind='sales'"#;
const READ_FINANCE_RECORD_SALES_INVOICE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_FINANCE_RECORD_SALES_INVOICE,
        sql: SQL_FINANCE_RECORD_SALES_INVOICE,
        bind_count: 0,
    };
pub const RD_FINANCE_RECORD_SALES_JOURNAL: &str = "commerce_rd_finance_record_sales_journal";
const SQL_FINANCE_RECORD_SALES_JOURNAL: &str = r#"WITH sales_payments AS MATERIALIZED (SELECT p.company_id,p.id FROM finance_payments p WHERE p.status='settled' AND (
   (EXISTS(SELECT 1 FROM finance_allocations a JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='receivable' WHERE o.kind='sales') owned_invoice ON owned_invoice.id=a.invoice_id AND owned_invoice.company_id=a.company_id WHERE a.payment_id=p.id AND a.company_id=p.company_id)
    AND NOT EXISTS(SELECT 1 FROM finance_allocations a WHERE a.payment_id=p.id AND (a.company_id<>p.company_id OR NOT EXISTS(SELECT 1 FROM (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='receivable' WHERE o.kind='sales') owned_invoice WHERE owned_invoice.id=a.invoice_id AND owned_invoice.company_id=a.company_id))))
   OR (NOT EXISTS(SELECT 1 FROM finance_allocations a WHERE a.payment_id=p.id) AND EXISTS(SELECT 1 FROM finance_refund_instructions instruction JOIN (SELECT b.company_id,b.id FROM finance_refund_obligations b JOIN (SELECT r.* FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales' JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='receivable' WHERE o.kind='sales') owned_invoice ON owned_invoice.id=r.invoice_id AND owned_invoice.company_id=r.company_id WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) r ON r.id=b.return_id AND r.company_id=b.company_id AND r.invoice_id=b.invoice_id AND r.credit_journal_id=b.source_credit_journal_id WHERE r.status='posted' AND b.billing_correction_id IS NULL) owned_refund ON owned_refund.id=instruction.obligation_id AND owned_refund.company_id=instruction.company_id WHERE instruction.payment_id=p.id AND instruction.company_id=p.company_id AND instruction.status='confirmed')))) SELECT o.company_id,f.journal_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id WHERE o.kind='sales' AND f.journal_id IS NOT NULL
   UNION SELECT g.company_id,g.journal_id id FROM commerce_goods_valuations g JOIN commerce_fulfillments f ON f.id=g.fulfillment_id AND f.journal_id=g.journal_id JOIN commerce_orders o ON o.id=f.order_id AND o.company_id=g.company_id WHERE o.kind='sales'
   UNION SELECT i.company_id,i.journal_id id FROM finance_invoices i JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='receivable' WHERE o.kind='sales') owned_invoice ON owned_invoice.id=i.id AND owned_invoice.company_id=i.company_id WHERE i.journal_id IS NOT NULL
   UNION SELECT g.company_id,g.fx_journal_id id FROM commerce_invoice_goods_carrying g JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='receivable' WHERE o.kind='sales') owned_invoice ON owned_invoice.id=g.invoice_id AND owned_invoice.company_id=g.company_id WHERE g.fx_journal_id IS NOT NULL
   UNION SELECT r.company_id,owned_journal.id FROM (SELECT r.* FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales' JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='receivable' WHERE o.kind='sales') owned_invoice ON owned_invoice.id=r.invoice_id AND owned_invoice.company_id=r.company_id WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) r CROSS JOIN LATERAL (VALUES(r.stock_journal_id),(r.credit_journal_id),(r.fx_journal_id),(r.goods_fx_journal_id)) owned_journal(id) WHERE owned_journal.id IS NOT NULL
   UNION SELECT p.company_id,owned_journal.id FROM finance_payments p JOIN sales_payments owned_payment ON owned_payment.id=p.id AND owned_payment.company_id=p.company_id CROSS JOIN LATERAL (VALUES(p.journal_id),(p.fx_journal_id)) owned_journal(id) WHERE owned_journal.id IS NOT NULL
   "#;
const READ_FINANCE_RECORD_SALES_JOURNAL: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_FINANCE_RECORD_SALES_JOURNAL,
        sql: SQL_FINANCE_RECORD_SALES_JOURNAL,
        bind_count: 0,
    };
pub const RD_FINANCE_RECORD_SALES_PAYMENT: &str = "commerce_rd_finance_record_sales_payment";
const SQL_FINANCE_RECORD_SALES_PAYMENT: &str = r#"SELECT p.company_id,p.id FROM finance_payments p WHERE p.status='settled' AND (
   (EXISTS(SELECT 1 FROM finance_allocations a JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='receivable' WHERE o.kind='sales') owned_invoice ON owned_invoice.id=a.invoice_id AND owned_invoice.company_id=a.company_id WHERE a.payment_id=p.id AND a.company_id=p.company_id)
    AND NOT EXISTS(SELECT 1 FROM finance_allocations a WHERE a.payment_id=p.id AND (a.company_id<>p.company_id OR NOT EXISTS(SELECT 1 FROM (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='receivable' WHERE o.kind='sales') owned_invoice WHERE owned_invoice.id=a.invoice_id AND owned_invoice.company_id=a.company_id))))
   OR (NOT EXISTS(SELECT 1 FROM finance_allocations a WHERE a.payment_id=p.id) AND EXISTS(SELECT 1 FROM finance_refund_instructions instruction JOIN (SELECT b.company_id,b.id FROM finance_refund_obligations b JOIN (SELECT r.* FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales' JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='receivable' WHERE o.kind='sales') owned_invoice ON owned_invoice.id=r.invoice_id AND owned_invoice.company_id=r.company_id WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) r ON r.id=b.return_id AND r.company_id=b.company_id AND r.invoice_id=b.invoice_id AND r.credit_journal_id=b.source_credit_journal_id WHERE r.status='posted' AND b.billing_correction_id IS NULL) owned_refund ON owned_refund.id=instruction.obligation_id AND owned_refund.company_id=instruction.company_id WHERE instruction.payment_id=p.id AND instruction.company_id=p.company_id AND instruction.status='confirmed')))"#;
const READ_FINANCE_RECORD_SALES_PAYMENT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_FINANCE_RECORD_SALES_PAYMENT,
        sql: SQL_FINANCE_RECORD_SALES_PAYMENT,
        bind_count: 0,
    };
pub const RD_FINANCE_RECORD_SALES_REFUND: &str = "commerce_rd_finance_record_sales_refund";
const SQL_FINANCE_RECORD_SALES_REFUND: &str = r#"SELECT b.company_id,b.id FROM finance_refund_obligations b JOIN (SELECT r.* FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales' JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='receivable' WHERE o.kind='sales') owned_invoice ON owned_invoice.id=r.invoice_id AND owned_invoice.company_id=r.company_id WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) r ON r.id=b.return_id AND r.company_id=b.company_id AND r.invoice_id=b.invoice_id AND r.credit_journal_id=b.source_credit_journal_id WHERE r.status='posted' AND b.billing_correction_id IS NULL"#;
const READ_FINANCE_RECORD_SALES_REFUND: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FINANCE_RECORD_SALES_REFUND,
    sql: SQL_FINANCE_RECORD_SALES_REFUND,
    bind_count: 0,
};
pub const RD_FINANCE_RECORD_SALES_SUPPLIER_BATCH: &str =
    "commerce_rd_finance_record_sales_supplier_batch";
const SQL_FINANCE_RECORD_SALES_SUPPLIER_BATCH: &str =
    r#"SELECT company_id,id FROM finance_supplier_batches WHERE FALSE"#;
const READ_FINANCE_RECORD_SALES_SUPPLIER_BATCH: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_FINANCE_RECORD_SALES_SUPPLIER_BATCH,
        sql: SQL_FINANCE_RECORD_SALES_SUPPLIER_BATCH,
        bind_count: 0,
    };
pub const RD_FINANCE_RECORD_PURCHASE_INVOICE: &str = "commerce_rd_finance_record_purchase_invoice";
const SQL_FINANCE_RECORD_PURCHASE_INVOICE: &str = r#"SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase'"#;
const READ_FINANCE_RECORD_PURCHASE_INVOICE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_FINANCE_RECORD_PURCHASE_INVOICE,
        sql: SQL_FINANCE_RECORD_PURCHASE_INVOICE,
        bind_count: 0,
    };
pub const RD_FINANCE_RECORD_PURCHASE_JOURNAL: &str = "commerce_rd_finance_record_purchase_journal";
const SQL_FINANCE_RECORD_PURCHASE_JOURNAL: &str = r#"WITH purchasing_payments AS MATERIALIZED (SELECT p.company_id,p.id FROM finance_payments p WHERE p.status='settled' AND (
   (EXISTS(SELECT 1 FROM finance_allocations a JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_invoice ON owned_invoice.id=a.invoice_id AND owned_invoice.company_id=a.company_id WHERE a.payment_id=p.id AND a.company_id=p.company_id)
    AND NOT EXISTS(SELECT 1 FROM finance_allocations a WHERE a.payment_id=p.id AND (a.company_id<>p.company_id OR NOT EXISTS(SELECT 1 FROM (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_invoice WHERE owned_invoice.id=a.invoice_id AND owned_invoice.company_id=a.company_id))))
   OR (NOT EXISTS(SELECT 1 FROM finance_allocations a WHERE a.payment_id=p.id) AND EXISTS(SELECT 1 FROM finance_refund_instructions instruction JOIN (SELECT b.company_id,b.id FROM finance_refund_obligations b JOIN (SELECT r.* FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='purchase' JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_invoice ON owned_invoice.id=r.invoice_id AND owned_invoice.company_id=r.company_id WHERE r.kind='supplier_return' AND r.status IN ('approved','posted')) r ON r.id=b.return_id AND r.company_id=b.company_id AND r.invoice_id=b.invoice_id AND r.credit_journal_id=b.source_credit_journal_id WHERE r.status='posted' AND b.billing_correction_id IS NULL) owned_refund ON owned_refund.id=instruction.obligation_id AND owned_refund.company_id=instruction.company_id WHERE instruction.payment_id=p.id AND instruction.company_id=p.company_id AND instruction.status='confirmed')))) SELECT o.company_id,f.journal_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id WHERE o.kind='purchase' AND f.journal_id IS NOT NULL
   UNION SELECT g.company_id,g.journal_id id FROM commerce_goods_valuations g JOIN commerce_fulfillments f ON f.id=g.fulfillment_id AND f.journal_id=g.journal_id JOIN commerce_orders o ON o.id=f.order_id AND o.company_id=g.company_id WHERE o.kind='purchase'
   UNION SELECT i.company_id,i.journal_id id FROM finance_invoices i JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_invoice ON owned_invoice.id=i.id AND owned_invoice.company_id=i.company_id WHERE i.journal_id IS NOT NULL
   UNION SELECT g.company_id,g.fx_journal_id id FROM commerce_invoice_goods_carrying g JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_invoice ON owned_invoice.id=g.invoice_id AND owned_invoice.company_id=g.company_id WHERE g.fx_journal_id IS NOT NULL
   UNION SELECT r.company_id,owned_journal.id FROM (SELECT r.* FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='purchase' JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_invoice ON owned_invoice.id=r.invoice_id AND owned_invoice.company_id=r.company_id WHERE r.kind='supplier_return' AND r.status IN ('approved','posted')) r CROSS JOIN LATERAL (VALUES(r.stock_journal_id),(r.credit_journal_id),(r.fx_journal_id),(r.goods_fx_journal_id)) owned_journal(id) WHERE owned_journal.id IS NOT NULL
   UNION SELECT p.company_id,owned_journal.id FROM finance_payments p JOIN purchasing_payments owned_payment ON owned_payment.id=p.id AND owned_payment.company_id=p.company_id CROSS JOIN LATERAL (VALUES(p.journal_id),(p.fx_journal_id)) owned_journal(id) WHERE owned_journal.id IS NOT NULL
   "#;
const READ_FINANCE_RECORD_PURCHASE_JOURNAL: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_FINANCE_RECORD_PURCHASE_JOURNAL,
        sql: SQL_FINANCE_RECORD_PURCHASE_JOURNAL,
        bind_count: 0,
    };
pub const RD_FINANCE_RECORD_PURCHASE_PAYMENT: &str = "commerce_rd_finance_record_purchase_payment";
const SQL_FINANCE_RECORD_PURCHASE_PAYMENT: &str = r#"SELECT p.company_id,p.id FROM finance_payments p WHERE p.status='settled' AND (
   (EXISTS(SELECT 1 FROM finance_allocations a JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_invoice ON owned_invoice.id=a.invoice_id AND owned_invoice.company_id=a.company_id WHERE a.payment_id=p.id AND a.company_id=p.company_id)
    AND NOT EXISTS(SELECT 1 FROM finance_allocations a WHERE a.payment_id=p.id AND (a.company_id<>p.company_id OR NOT EXISTS(SELECT 1 FROM (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_invoice WHERE owned_invoice.id=a.invoice_id AND owned_invoice.company_id=a.company_id))))
   OR (NOT EXISTS(SELECT 1 FROM finance_allocations a WHERE a.payment_id=p.id) AND EXISTS(SELECT 1 FROM finance_refund_instructions instruction JOIN (SELECT b.company_id,b.id FROM finance_refund_obligations b JOIN (SELECT r.* FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='purchase' JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_invoice ON owned_invoice.id=r.invoice_id AND owned_invoice.company_id=r.company_id WHERE r.kind='supplier_return' AND r.status IN ('approved','posted')) r ON r.id=b.return_id AND r.company_id=b.company_id AND r.invoice_id=b.invoice_id AND r.credit_journal_id=b.source_credit_journal_id WHERE r.status='posted' AND b.billing_correction_id IS NULL) owned_refund ON owned_refund.id=instruction.obligation_id AND owned_refund.company_id=instruction.company_id WHERE instruction.payment_id=p.id AND instruction.company_id=p.company_id AND instruction.status='confirmed')))"#;
const READ_FINANCE_RECORD_PURCHASE_PAYMENT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_FINANCE_RECORD_PURCHASE_PAYMENT,
        sql: SQL_FINANCE_RECORD_PURCHASE_PAYMENT,
        bind_count: 0,
    };
pub const RD_FINANCE_RECORD_PURCHASE_REFUND: &str = "commerce_rd_finance_record_purchase_refund";
const SQL_FINANCE_RECORD_PURCHASE_REFUND: &str = r#"SELECT b.company_id,b.id FROM finance_refund_obligations b JOIN (SELECT r.* FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='purchase' JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id JOIN (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_invoice ON owned_invoice.id=r.invoice_id AND owned_invoice.company_id=r.company_id WHERE r.kind='supplier_return' AND r.status IN ('approved','posted')) r ON r.id=b.return_id AND r.company_id=b.company_id AND r.invoice_id=b.invoice_id AND r.credit_journal_id=b.source_credit_journal_id WHERE r.status='posted' AND b.billing_correction_id IS NULL"#;
const READ_FINANCE_RECORD_PURCHASE_REFUND: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_FINANCE_RECORD_PURCHASE_REFUND,
        sql: SQL_FINANCE_RECORD_PURCHASE_REFUND,
        bind_count: 0,
    };
pub const RD_FINANCE_RECORD_PURCHASE_SUPPLIER_BATCH: &str =
    "commerce_rd_finance_record_purchase_supplier_batch";
const SQL_FINANCE_RECORD_PURCHASE_SUPPLIER_BATCH: &str = r#"SELECT b.company_id,b.id FROM finance_supplier_batches b WHERE EXISTS(SELECT 1 FROM finance_supplier_instructions item WHERE item.batch_id=b.id) AND NOT EXISTS(SELECT 1 FROM finance_supplier_instructions item WHERE item.batch_id=b.id AND NOT EXISTS(SELECT 1 FROM (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_invoice WHERE owned_invoice.id=item.invoice_id AND owned_invoice.company_id=b.company_id))"#;
const READ_FINANCE_RECORD_PURCHASE_SUPPLIER_BATCH: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_FINANCE_RECORD_PURCHASE_SUPPLIER_BATCH,
        sql: SQL_FINANCE_RECORD_PURCHASE_SUPPLIER_BATCH,
        bind_count: 0,
    };
/// Native authority for the Commerce closed projection texts formerly in
/// `projection-source-dedupe-sql.ts` (retire.commerce.next-read-family-22):
/// the exact `closedProjectionHead` renders byte-for-byte, plus the shared
/// sales-fulfillment FROM/WHERE tail. Zero binds; resolved on the validated
/// fragment channel outside the standalone-read registry. The dedupe
/// products/order-lines renders differ from `RD_PROJECTION_*` by the extra
/// `item_type` column there, so they are not reused.
pub const RD_DEDUPE_FULFILLMENTS: &str = "commerce_rd_dedupe_fulfillments";
const SQL_DEDUPE_FULFILLMENTS: &str = r#"SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments"#;
const READ_DEDUPE_FULFILLMENTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_DEDUPE_FULFILLMENTS,
    sql: SQL_DEDUPE_FULFILLMENTS,
    bind_count: 0,
};
pub const RD_DEDUPE_ORDERS: &str = "commerce_rd_dedupe_orders";
const SQL_DEDUPE_ORDERS: &str = r#"SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders"#;
const READ_DEDUPE_ORDERS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_DEDUPE_ORDERS,
    sql: SQL_DEDUPE_ORDERS,
    bind_count: 0,
};
pub const RD_DEDUPE_PRODUCTS: &str = "commerce_rd_dedupe_products";
const SQL_DEDUPE_PRODUCTS: &str = r#"SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products"#;
const READ_DEDUPE_PRODUCTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_DEDUPE_PRODUCTS,
    sql: SQL_DEDUPE_PRODUCTS,
    bind_count: 0,
};
pub const RD_DEDUPE_RETURNS: &str = "commerce_rd_dedupe_returns";
const SQL_DEDUPE_RETURNS: &str = r#"SELECT "id","company_id","branch_id","order_id","fulfillment_id","invoice_id","kind","number","return_date","reason","status","subtotal_minor","tax_minor","total_minor","stock_journal_id","credit_journal_id","version","requested_by","approved_by","created_at","updated_at","credited_minor","refund_minor","base_credit_minor","base_credited_minor","base_refund_minor","fx_journal_id","goods_fx_journal_id" FROM commerce_returns"#;
const READ_DEDUPE_RETURNS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_DEDUPE_RETURNS,
    sql: SQL_DEDUPE_RETURNS,
    bind_count: 0,
};
pub const RD_DEDUPE_SETTINGS: &str = "commerce_rd_dedupe_settings";
const SQL_DEDUPE_SETTINGS: &str = r#"SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings"#;
const READ_DEDUPE_SETTINGS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_DEDUPE_SETTINGS,
    sql: SQL_DEDUPE_SETTINGS,
    bind_count: 0,
};
pub const RD_DEDUPE_WAREHOUSES: &str = "commerce_rd_dedupe_warehouses";
const SQL_DEDUPE_WAREHOUSES: &str = r#"SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses"#;
const READ_DEDUPE_WAREHOUSES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_DEDUPE_WAREHOUSES,
    sql: SQL_DEDUPE_WAREHOUSES,
    bind_count: 0,
};
pub const RD_DEDUPE_FULFILLMENT_LINES: &str = "commerce_rd_dedupe_fulfillment_lines";
const SQL_DEDUPE_FULFILLMENT_LINES: &str = r#"SELECT "id","fulfillment_id","order_line_id","quantity_milli","value_minor","subtotal_minor","tax_minor","stock_currency" FROM commerce_fulfillment_lines"#;
const READ_DEDUPE_FULFILLMENT_LINES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_DEDUPE_FULFILLMENT_LINES,
    sql: SQL_DEDUPE_FULFILLMENT_LINES,
    bind_count: 0,
};
pub const RD_DEDUPE_FULFILLMENT_EVIDENCE: &str = "commerce_rd_dedupe_fulfillment_evidence";
const SQL_DEDUPE_FULFILLMENT_EVIDENCE: &str = r#"SELECT "fulfillment_id","attachment_id","linked_by","linked_at" FROM commerce_fulfillment_evidence"#;
const READ_DEDUPE_FULFILLMENT_EVIDENCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_DEDUPE_FULFILLMENT_EVIDENCE,
    sql: SQL_DEDUPE_FULFILLMENT_EVIDENCE,
    bind_count: 0,
};
pub const RD_DEDUPE_ORDER_LINES: &str = "commerce_rd_dedupe_order_lines";
const SQL_DEDUPE_ORDER_LINES: &str = r#"SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps" FROM commerce_order_lines"#;
const READ_DEDUPE_ORDER_LINES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_DEDUPE_ORDER_LINES,
    sql: SQL_DEDUPE_ORDER_LINES,
    bind_count: 0,
};
pub const RD_DEDUPE_FULFILLMENTS_WITH_COMPLETION: &str =
    "commerce_rd_dedupe_fulfillments_with_completion";
const SQL_DEDUPE_FULFILLMENTS_WITH_COMPLETION: &str = r#"SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note","completion_kind","completion_note" FROM commerce_fulfillments"#;
const READ_DEDUPE_FULFILLMENTS_WITH_COMPLETION: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_DEDUPE_FULFILLMENTS_WITH_COMPLETION,
        sql: SQL_DEDUPE_FULFILLMENTS_WITH_COMPLETION,
        bind_count: 0,
    };
pub const RD_DEDUPE_SALES_FULFILLMENT_FROM: &str = "commerce_rd_dedupe_sales_fulfillment_from";
const SQL_DEDUPE_SALES_FULFILLMENT_FROM: &str =
    "FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE o.kind='sales'";
const READ_DEDUPE_SALES_FULFILLMENT_FROM: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_DEDUPE_SALES_FULFILLMENT_FROM,
        sql: SQL_DEDUPE_SALES_FULFILLMENT_FROM,
        bind_count: 0,
    };
/// Native successor of the production `commerceReturnsPointSql('COUNT(*)', …)`
/// render formerly in `guarded-source-dedupe-sql.ts`
/// (retire.commerce.next-read-family-22). The caller binds
/// `[company_id, end_date]`; registered in `STATEMENTS` (not the zero-bind
/// fragment channel) with its exact two binds.
pub const RD_DEDUPE_RETURNS_PENDING_REFUND_COUNT: &str =
    "commerce_rd_dedupe_returns_pending_refund_count";
const SQL_DEDUPE_RETURNS_PENDING_REFUND_COUNT: &str = "SELECT COUNT(*) FROM commerce_returns WHERE company_id=? AND status='approved' AND return_date<=?";
const READ_DEDUPE_RETURNS_PENDING_REFUND_COUNT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_DEDUPE_RETURNS_PENDING_REFUND_COUNT,
        sql: SQL_DEDUPE_RETURNS_PENDING_REFUND_COUNT,
        bind_count: 2,
    };
/// r25 composite-query source fragments are owner-authorised SQL text, not
/// standalone scoped reads: cross-owner package witnesses embed them in larger
/// statements. They live outside `STATEMENTS` (registry census unchanged) but
/// are route-resolvable through `read_statement` since
/// retire.commerce.posting-builteng-recent: the validated fragment channel
/// (PMS/legal precedent) exposes each kind with its exact zero bind count, so
/// TypeScript consumers plan the Rust-owned text instead of embedding literals.
/// The route enforces the bind count; no caller SQL is accepted.
pub const SOURCE_FRAGMENTS: &[NativeCommerceReadStatement] = &[
    READ_SALES_SETTLEMENT_LINES,
    READ_SUPPLY_SETTLEMENT_LINES,
    READ_SALES_PACKAGE_ORDERS,
    READ_SALES_PACKAGE_DELIVERIES,
    READ_SALES_PACKAGE_DELIVERY_LINES,
    READ_SALES_PACKAGE_RETURNS,
    READ_SALES_PACKAGE_RETURN_LINES,
    READ_SALES_PACKAGE_RETURN_LOTS,
    READ_SALES_PACKAGE_GOODS_VALUATIONS,
    READ_SALES_PACKAGE_INVOICE_CARRYING,
    READ_SALES_PACKAGE_WAREHOUSES,
    READ_SALES_PACKAGE_PRODUCTS,
    READ_SALES_PACKAGE_STOCK,
    READ_SALES_PACKAGE_STOCK_MOVES,
    READ_SALES_PACKAGE_RETURN_STOCK_MOVES,
    READ_SUPPLY_PACKAGE_ORDERS,
    READ_SUPPLY_PACKAGE_GOODS_VALUATIONS,
    READ_SUPPLY_PACKAGE_INVOICE_CARRYING,
    READ_SUPPLY_PACKAGE_RECEIPTS,
    READ_SUPPLY_PACKAGE_RECEIPT_LINES,
    READ_SUPPLY_PACKAGE_RETURNS,
    READ_SUPPLY_PACKAGE_RETURN_LINES,
    READ_SUPPLY_PACKAGE_WAREHOUSES,
    READ_SUPPLY_PACKAGE_PRODUCTS,
    READ_PROJECTION_ORDER_LINES,
    READ_PROJECTION_PRODUCTS,
    READ_PROJECTION_RETURN_LINES,
    READ_PROJECTION_RETURN_LOT_ALLOCATIONS,
    READ_ECOMMERCE_SETTLEMENT_ORDERS,
    READ_ECOMMERCE_SETTLEMENT_DELIVERIES,
    READ_ECOMMERCE_SETTLEMENT_DELIVERY_LINES,
    READ_ECOMMERCE_SETTLEMENT_RETURNS,
    READ_ECOMMERCE_SETTLEMENT_RETURN_LINES,
    READ_ECOMMERCE_SETTLEMENT_RETURN_LOTS,
    READ_ECOMMERCE_SETTLEMENT_GOODS_VALUATIONS,
    READ_ECOMMERCE_SETTLEMENT_INVOICE_CARRYING,
    READ_FINANCE_RECORD_SALES_INVOICE,
    READ_FINANCE_RECORD_SALES_JOURNAL,
    READ_FINANCE_RECORD_SALES_PAYMENT,
    READ_FINANCE_RECORD_SALES_REFUND,
    READ_FINANCE_RECORD_SALES_SUPPLIER_BATCH,
    READ_FINANCE_RECORD_PURCHASE_INVOICE,
    READ_FINANCE_RECORD_PURCHASE_JOURNAL,
    READ_FINANCE_RECORD_PURCHASE_PAYMENT,
    READ_FINANCE_RECORD_PURCHASE_REFUND,
    READ_FINANCE_RECORD_PURCHASE_SUPPLIER_BATCH,
    READ_DEDUPE_FULFILLMENTS,
    READ_DEDUPE_ORDERS,
    READ_DEDUPE_PRODUCTS,
    READ_DEDUPE_RETURNS,
    READ_DEDUPE_SETTINGS,
    READ_DEDUPE_WAREHOUSES,
    READ_DEDUPE_FULFILLMENT_LINES,
    READ_DEDUPE_FULFILLMENT_EVIDENCE,
    READ_DEDUPE_ORDER_LINES,
    READ_DEDUPE_FULFILLMENTS_WITH_COMPLETION,
    READ_DEDUPE_SALES_FULFILLMENT_FROM,
    READ_LANDED_COST_RECEIPT_SOURCES,
    READ_SOURCE_SCOPE_STAFF,
    READ_SOURCE_SCOPE_STAFF_READ_DENIED,
    READ_SOURCE_SCOPE_INBOX,
    READ_SOURCE_SCOPE_INBOX_READ_DENIED,
    READ_SOURCE_SCOPE_RECORDS,
    READ_SOURCE_SCOPE_RECORDS_READ_DENIED,
    READ_MANUFACTURING_POSTING_RECEIPT_ROWS,
    READ_SERVICE_PARTS_POSTING_SOURCE_ROWS,
    READ_SALES_GOODS_POSTING_SOURCES,
    READ_SCHEDULED_FEATURE_EXISTS_HEAD,
    READ_SCHEDULED_FEATURE_ENG_PREFIX,
    READ_SCHEDULED_FEATURE_ENG_TAIL,
    READ_SCHEDULED_FEATURE_PROD_TAIL,
    READ_CRM_ORDER_SOURCES,
    READ_QUALITY_ORIGIN_ROWS,
];

/// Resolve an owner source fragment by kind. Unregistered kinds fail closed.
pub fn source_fragment(kind: &str) -> Option<&'static NativeCommerceReadStatement> {
    SOURCE_FRAGMENTS
        .iter()
        .find(|statement| statement.kind == kind)
}

/// Scheduled-fragment contract (PMS `PMS_SCHEDULED_FEATURE_*` precedent).
/// The TypeScript posting-entry gates planned these heads through the
/// `RD_SCHEDULED_FEATURE_*` kinds below and validate the PMS-rendered
/// scheduled fragments against them exactly (prefix/suffix, single rollout
/// occurrence, no foreign acceptance/engineering segments) before
/// dispatching to the scheduled, built or engineering planner kinds;
/// anything else fails closed. Sole owner since
/// retire.commerce.next-read-family-26: the TypeScript bridge carries no
/// fragment literals.
pub const COMMERCE_SCHEDULED_FEATURE_EXISTS_HEAD: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={company} AND f.module_id='{module}' AND ";
pub const COMMERCE_SCHEDULED_FEATURE_ENG_PREFIX: &str = "(SELECT (";
pub const COMMERCE_SCHEDULED_FEATURE_ENG_TAIL: &str =
    "FROM (SELECT {company}::text company_id) engineering_subject)";
pub const COMMERCE_SCHEDULED_FEATURE_PROD_TAIL: &str = "AND FALSE)) END))";

/// Family-26 scheduled-fragment plan kinds: byte-exact successors of the
/// retired `COMMERCE_SCHEDULED_FRAGMENT_CONTRACT` fields in
/// `native-commerce-read.ts`. Zero binds; the `{company}`/`{module}` slots
/// are filled single-pass in TypeScript after planning.
pub const RD_SCHEDULED_FEATURE_EXISTS_HEAD: &str = "commerce_rd_scheduled_feature_exists_head";
const READ_SCHEDULED_FEATURE_EXISTS_HEAD: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SCHEDULED_FEATURE_EXISTS_HEAD,
        sql: COMMERCE_SCHEDULED_FEATURE_EXISTS_HEAD,
        bind_count: 0,
    };
pub const RD_SCHEDULED_FEATURE_ENG_PREFIX: &str = "commerce_rd_scheduled_feature_eng_prefix";
const READ_SCHEDULED_FEATURE_ENG_PREFIX: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SCHEDULED_FEATURE_ENG_PREFIX,
        sql: COMMERCE_SCHEDULED_FEATURE_ENG_PREFIX,
        bind_count: 0,
    };
pub const RD_SCHEDULED_FEATURE_ENG_TAIL: &str = "commerce_rd_scheduled_feature_eng_tail";
const READ_SCHEDULED_FEATURE_ENG_TAIL: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SCHEDULED_FEATURE_ENG_TAIL,
    sql: COMMERCE_SCHEDULED_FEATURE_ENG_TAIL,
    bind_count: 0,
};
pub const RD_SCHEDULED_FEATURE_PROD_TAIL: &str = "commerce_rd_scheduled_feature_prod_tail";
const READ_SCHEDULED_FEATURE_PROD_TAIL: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SCHEDULED_FEATURE_PROD_TAIL,
    sql: COMMERCE_SCHEDULED_FEATURE_PROD_TAIL,
    bind_count: 0,
};

/// Native successor of the r15 Billing test-finance schema-ready probe. The
/// owner table literal is fixed; the caller sends no binds.
pub const RD_BILLING_TEST_FINANCE_SCHEMA: &str = "commerce_rd_billing_test_finance_schema";
const SQL_BILLING_TEST_FINANCE_SCHEMA: &str =
    "SELECT to_regclass('billing_test_finance_documents') IS NOT NULL ready";
const READ_BILLING_TEST_FINANCE_SCHEMA: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_BILLING_TEST_FINANCE_SCHEMA,
    sql: SQL_BILLING_TEST_FINANCE_SCHEMA,
    bind_count: 0,
};

/// Native successor of the r15 existing Manufacturing posting schema-ready
/// probe. The owner table literal is fixed; the caller sends no binds.
pub const RD_MFG_EXISTING_POSTING_SCHEMA: &str = "commerce_rd_mfg_existing_posting_schema";
const SQL_MFG_EXISTING_POSTING_SCHEMA: &str =
    "SELECT to_regclass('commerce_mfg_existing_posting_confirmations') IS NOT NULL ready";
const READ_MFG_EXISTING_POSTING_SCHEMA: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_MFG_EXISTING_POSTING_SCHEMA,
    sql: SQL_MFG_EXISTING_POSTING_SCHEMA,
    bind_count: 0,
};

/// Native successor of the legacy attachment owner scope read. The only
/// closed descriptor is `commerce_order_delivery` on `commerce_orders`; the
/// caller binds `[id]` and an unknown kind fails closed before planning.
pub const RD_LEGACY_ATTACHMENT_SCOPE: &str = "commerce_rd_legacy_attachment_scope";
const SQL_LEGACY_ATTACHMENT_SCOPE: &str = "SELECT company_id,branch_id branch_id,department_id department_id,version FROM commerce_orders WHERE id=?";
const READ_LEGACY_ATTACHMENT_SCOPE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_LEGACY_ATTACHMENT_SCOPE,
    sql: SQL_LEGACY_ATTACHMENT_SCOPE,
    bind_count: 1,
};

/// Native successor of the expense-posting prerequisite settings-source read.
/// The caller binds `[company_id]`; the `s` alias stays in the retired literal.
pub const RD_EXPENSE_PREREQUISITE_SETTINGS_SOURCE: &str =
    "commerce_rd_expense_prerequisite_settings_source";
const SQL_EXPENSE_PREREQUISITE_SETTINGS_SOURCE: &str =
    "SELECT to_jsonb(s)::text source FROM commerce_settings s WHERE s.company_id=?";
const READ_EXPENSE_PREREQUISITE_SETTINGS_SOURCE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXPENSE_PREREQUISITE_SETTINGS_SOURCE,
        sql: SQL_EXPENSE_PREREQUISITE_SETTINGS_SOURCE,
        bind_count: 1,
    };

const SUPPLIER_BILL_RECEIPT_IDS_SQL: &str = "SELECT f.id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id AND o.company_id=$1 AND o.kind='purchase' WHERE f.invoice_id=$2 ORDER BY f.id";

/// Read original Purchase receipt IDs inside the caller's source-lease unit.
pub async fn supplier_bill_receipt_ids(
    connection: &mut PgConnection,
    company_id: &CompanyId,
    invoice_id: &RecordId,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(SUPPLIER_BILL_RECEIPT_IDS_SQL)
        .bind(company_id.as_str())
        .bind(invoice_id.as_str())
        .fetch_all(connection)
        .await
}

/// Native successor of the POS private-image product version probe. The caller
/// binds `[product_id, company_id]` in that order.
pub const RD_POS_PRODUCT_VERSION: &str = "commerce_rd_pos_product_version";
const SQL_POS_PRODUCT_VERSION: &str =
    "SELECT version FROM commerce_products WHERE id=? AND company_id=?";
const READ_POS_PRODUCT_VERSION: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POS_PRODUCT_VERSION,
    sql: SQL_POS_PRODUCT_VERSION,
    bind_count: 2,
};

/// Native successor of the POS private-image product projection. The caller
/// binds `[product_id, company_id]`; the `product` alias stays in the literal.
pub const RD_POS_PRODUCT_IMAGE: &str = "commerce_rd_pos_product_image";
const SQL_POS_PRODUCT_IMAGE: &str = "SELECT to_jsonb(product)::text image FROM commerce_products product WHERE product.id=? AND product.company_id=?";
const READ_POS_PRODUCT_IMAGE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POS_PRODUCT_IMAGE,
    sql: SQL_POS_PRODUCT_IMAGE,
    bind_count: 2,
};

/// Native successor of the landed-cost receipt-line read. The caller binds
/// `[fulfillment_id]`; the three-table join and ordinal order stay verbatim.
pub const RD_LANDED_COST_RECEIPT_LINES: &str = "commerce_rd_landed_cost_receipt_lines";
const SQL_LANDED_COST_RECEIPT_LINES: &str = "SELECT fl.*,ol.product_id,p.tracking_mode FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id JOIN commerce_products p ON p.id=ol.product_id WHERE fl.fulfillment_id=? ORDER BY ol.ordinal";
const READ_LANDED_COST_RECEIPT_LINES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_LANDED_COST_RECEIPT_LINES,
    sql: SQL_LANDED_COST_RECEIPT_LINES,
    bind_count: 1,
};

/// Native successor of the landed-cost posting-config read. The caller binds
/// `[company_id]`.
pub const RD_LANDED_COST_POSTING_CONFIG: &str = "commerce_rd_landed_cost_posting_config";
const SQL_LANDED_COST_POSTING_CONFIG: &str =
    "SELECT chart_id,inventory_account_id FROM commerce_settings WHERE company_id=?";
const READ_LANDED_COST_POSTING_CONFIG: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_LANDED_COST_POSTING_CONFIG,
    sql: SQL_LANDED_COST_POSTING_CONFIG,
    bind_count: 1,
};

/// Native authority for the transit active-location guard predicate. The
/// caller binds `[warehouse_id, company_id, branch_id]`; the workflow assertion
/// runs this exact text on its own command unit.
pub const RD_TRANSIT_ACTIVE_LOCATION: &str = "commerce_rd_transit_active_location";
const SQL_TRANSIT_ACTIVE_LOCATION: &str = "EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND status='active')";
const READ_TRANSIT_ACTIVE_LOCATION: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_TRANSIT_ACTIVE_LOCATION,
    sql: SQL_TRANSIT_ACTIVE_LOCATION,
    bind_count: 3,
};

/// Native authority for the transit product-version guard predicate. The
/// caller binds `[product_id, company_id, version]`.
pub const RD_TRANSIT_PRODUCT_VERSION: &str = "commerce_rd_transit_product_version";
const SQL_TRANSIT_PRODUCT_VERSION: &str = "EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND status='active' AND version=?)";
const READ_TRANSIT_PRODUCT_VERSION: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_TRANSIT_PRODUCT_VERSION,
    sql: SQL_TRANSIT_PRODUCT_VERSION,
    bind_count: 3,
};

/// Native authority for the reserve-path warehouse/product active guard. The
/// caller binds `[warehouse_id, product_id, company_id]`.
pub const RD_GUARD_WAREHOUSE_PRODUCT_ACTIVE: &str = "commerce_rd_guard_warehouse_product_active";
const SQL_GUARD_WAREHOUSE_PRODUCT_ACTIVE: &str = "EXISTS(SELECT 1 FROM commerce_warehouses w JOIN commerce_products p ON p.company_id=w.company_id WHERE w.id=? AND p.id=? AND w.company_id=? AND w.status='active' AND p.status='active')";
const READ_GUARD_WAREHOUSE_PRODUCT_ACTIVE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_WAREHOUSE_PRODUCT_ACTIVE,
        sql: SQL_GUARD_WAREHOUSE_PRODUCT_ACTIVE,
        bind_count: 3,
    };

/// Native authority for the return-line remaining-quantity guard. The caller
/// binds `[fulfillment_line_id, quantity, order_line_id, fulfillment_id]`.
pub const RD_GUARD_RETURN_LINE_REMAINING: &str = "commerce_rd_guard_return_line_remaining";
const SQL_GUARD_RETURN_LINE_REMAINING: &str = "(SELECT quantity_milli-COALESCE((SELECT SUM(rl.quantity_milli) FROM commerce_return_lines rl JOIN commerce_returns r ON r.id=rl.return_id WHERE rl.fulfillment_line_id=? AND r.status!='rejected'),0)>=? FROM commerce_fulfillment_lines WHERE id=? AND fulfillment_id=?)";
const READ_GUARD_RETURN_LINE_REMAINING: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_RETURN_LINE_REMAINING,
    sql: SQL_GUARD_RETURN_LINE_REMAINING,
    bind_count: 4,
};

/// Native authority for the order-line fulfilled-quantity guard. The caller
/// binds `[order_line_id, fulfilled_milli, remaining_quantity]`.
pub const RD_GUARD_ORDER_LINE_FULFILLABLE: &str = "commerce_rd_guard_order_line_fulfillable";
const SQL_GUARD_ORDER_LINE_FULFILLABLE: &str = "EXISTS(SELECT 1 FROM commerce_order_lines WHERE id=? AND fulfilled_milli=? AND quantity_milli-fulfilled_milli>=?)";
const READ_GUARD_ORDER_LINE_FULFILLABLE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ORDER_LINE_FULFILLABLE,
        sql: SQL_GUARD_ORDER_LINE_FULFILLABLE,
        bind_count: 3,
    };

/// Native authority for the un-invoiced fulfillment version guard. The caller
/// binds `[fulfillment_id, version]`.
pub const RD_GUARD_FULFILLMENT_INVOICE_ABSENT: &str =
    "commerce_rd_guard_fulfillment_invoice_absent";
const SQL_GUARD_FULFILLMENT_INVOICE_ABSENT: &str =
    "EXISTS(SELECT 1 FROM commerce_fulfillments WHERE id=? AND version=? AND invoice_id IS NULL)";
const READ_GUARD_FULFILLMENT_INVOICE_ABSENT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_FULFILLMENT_INVOICE_ABSENT,
        sql: SQL_GUARD_FULFILLMENT_INVOICE_ABSENT,
        bind_count: 2,
    };

/// Native authority for the requested-return version guard. The caller binds
/// `[return_id, company_id, version]`.
pub const RD_GUARD_RETURN_REQUESTED_VERSION: &str = "commerce_rd_guard_return_requested_version";
const SQL_GUARD_RETURN_REQUESTED_VERSION: &str = "EXISTS(SELECT 1 FROM commerce_returns WHERE id=? AND company_id=? AND status='requested' AND version=?)";
const READ_GUARD_RETURN_REQUESTED_VERSION: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_RETURN_REQUESTED_VERSION,
        sql: SQL_GUARD_RETURN_REQUESTED_VERSION,
        bind_count: 3,
    };

/// Native authority for the active-product version guard. The caller binds
/// `[product_id, version]`.
pub const RD_GUARD_PRODUCT_ACTIVE_VERSION: &str = "commerce_rd_guard_product_active_version";
const SQL_GUARD_PRODUCT_ACTIVE_VERSION: &str =
    "EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND version=? AND status='active')";
const READ_GUARD_PRODUCT_ACTIVE_VERSION: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_PRODUCT_ACTIVE_VERSION,
        sql: SQL_GUARD_PRODUCT_ACTIVE_VERSION,
        bind_count: 2,
    };

/// Native authority for the active-product company guard. The caller binds
/// `[product_id, company_id]`.
pub const RD_GUARD_PRODUCT_COMPANY_ACTIVE: &str = "commerce_rd_guard_product_company_active";
const SQL_GUARD_PRODUCT_COMPANY_ACTIVE: &str =
    "EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND status='active')";
const READ_GUARD_PRODUCT_COMPANY_ACTIVE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_PRODUCT_COMPANY_ACTIVE,
        sql: SQL_GUARD_PRODUCT_COMPANY_ACTIVE,
        bind_count: 2,
    };

/// Native authority for the active-warehouse version guard. The caller binds
/// `[warehouse_id, version]`.
pub const RD_GUARD_WAREHOUSE_VERSION_ACTIVE: &str = "commerce_rd_guard_warehouse_version_active";
const SQL_GUARD_WAREHOUSE_VERSION_ACTIVE: &str =
    "EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND version=? AND status='active')";
const READ_GUARD_WAREHOUSE_VERSION_ACTIVE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_WAREHOUSE_VERSION_ACTIVE,
        sql: SQL_GUARD_WAREHOUSE_VERSION_ACTIVE,
        bind_count: 2,
    };

/// Native authority for the active-warehouse company guard. The caller binds
/// `[warehouse_id, company_id]`.
pub const RD_GUARD_WAREHOUSE_COMPANY_ACTIVE: &str = "commerce_rd_guard_warehouse_company_active";
const SQL_GUARD_WAREHOUSE_COMPANY_ACTIVE: &str =
    "EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND status='active')";
const READ_GUARD_WAREHOUSE_COMPANY_ACTIVE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_WAREHOUSE_COMPANY_ACTIVE,
        sql: SQL_GUARD_WAREHOUSE_COMPANY_ACTIVE,
        bind_count: 2,
    };

/// Native authority for the branch-scoped active-warehouse version guard. The
/// caller binds `[warehouse_id, company_id, branch_id, version]`.
pub const RD_GUARD_WAREHOUSE_BRANCH_VERSION_ACTIVE: &str =
    "commerce_rd_guard_warehouse_branch_version_active";
const SQL_GUARD_WAREHOUSE_BRANCH_VERSION_ACTIVE: &str = "EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND version=? AND status='active')";
const READ_GUARD_WAREHOUSE_BRANCH_VERSION_ACTIVE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_WAREHOUSE_BRANCH_VERSION_ACTIVE,
        sql: SQL_GUARD_WAREHOUSE_BRANCH_VERSION_ACTIVE,
        bind_count: 4,
    };

/// Native authority for the company-scoped product version guard. The caller
/// binds `[product_id, company_id, version]`.
pub const RD_GUARD_PRODUCT_COMPANY_VERSION: &str = "commerce_rd_guard_product_company_version";
const SQL_GUARD_PRODUCT_COMPANY_VERSION: &str =
    "EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND version=?)";
const READ_GUARD_PRODUCT_COMPANY_VERSION: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_PRODUCT_COMPANY_VERSION,
        sql: SQL_GUARD_PRODUCT_COMPANY_VERSION,
        bind_count: 3,
    };

/// Native authority for the branch-scoped warehouse version guard. The caller
/// binds `[warehouse_id, company_id, branch_id, version]`.
pub const RD_GUARD_WAREHOUSE_COMPANY_BRANCH_VERSION: &str =
    "commerce_rd_guard_warehouse_company_branch_version";
const SQL_GUARD_WAREHOUSE_COMPANY_BRANCH_VERSION: &str = "EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND version=?)";
const READ_GUARD_WAREHOUSE_COMPANY_BRANCH_VERSION: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_WAREHOUSE_COMPANY_BRANCH_VERSION,
        sql: SQL_GUARD_WAREHOUSE_COMPANY_BRANCH_VERSION,
        bind_count: 4,
    };

/// Native successor of the Commerce→Inventory stock absence guard. The caller binds `[warehouse_id, product_id]`.
pub const RD_GUARD_STOCK_ABSENT: &str = "commerce_rd_guard_stock_absent";
const SQL_GUARD_STOCK_ABSENT: &str = "NOT EXISTS(SELECT 1 FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=?)";
const READ_GUARD_STOCK_ABSENT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_STOCK_ABSENT,
    sql: SQL_GUARD_STOCK_ABSENT,
    bind_count: 2,
};

/// Native successor of the Commerce→Inventory stock version guard. The caller binds `[warehouse_id, product_id, version]`.
pub const RD_GUARD_STOCK_VERSION: &str = "commerce_rd_guard_stock_version";
const SQL_GUARD_STOCK_VERSION: &str = "EXISTS(SELECT 1 FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? AND version=?)";
const READ_GUARD_STOCK_VERSION: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_STOCK_VERSION,
    sql: SQL_GUARD_STOCK_VERSION,
    bind_count: 3,
};

/// Native successor of the Commerce→Inventory stock snapshot guard. The caller binds `[warehouse_id, product_id, version, quantity_milli, value_minor]`.
pub const RD_GUARD_STOCK_SNAPSHOT: &str = "commerce_rd_guard_stock_snapshot";
const SQL_GUARD_STOCK_SNAPSHOT: &str = "EXISTS(SELECT 1 FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? AND version=? AND quantity_milli=? AND value_minor=?)";
const READ_GUARD_STOCK_SNAPSHOT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_STOCK_SNAPSHOT,
    sql: SQL_GUARD_STOCK_SNAPSHOT,
    bind_count: 5,
};

/// Native successor of the production stock issue guard. The caller binds `[warehouse_id, product_id, version, quantity_milli, value_minor]`.
pub const RD_GUARD_STOCK_ISSUE: &str = "commerce_rd_guard_stock_issue";
const SQL_GUARD_STOCK_ISSUE: &str = "EXISTS(SELECT 1 FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? AND version=? AND quantity_milli>=? AND value_minor>=?)";
const READ_GUARD_STOCK_ISSUE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_STOCK_ISSUE,
    sql: SQL_GUARD_STOCK_ISSUE,
    bind_count: 5,
};

/// Native successor of the production reserve-availability guard, including the Inventory reservation sum. The caller binds `[warehouse_id, product_id, warehouse_id, product_id, required]`.
pub const RD_GUARD_STOCK_RESERVE_AVAILABILITY: &str =
    "commerce_rd_guard_stock_reserve_availability";
const SQL_GUARD_STOCK_RESERVE_AVAILABILITY: &str = "COALESCE((SELECT quantity_milli FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=?),0)-COALESCE((SELECT sum(quantity_milli) FROM inventory_active_reservations WHERE warehouse_id=? AND product_id=?),0)>=?";
const READ_GUARD_STOCK_RESERVE_AVAILABILITY: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_STOCK_RESERVE_AVAILABILITY,
        sql: SQL_GUARD_STOCK_RESERVE_AVAILABILITY,
        bind_count: 5,
    };

/// Native successor of the empty-warehouse stock guard. The caller binds `[warehouse_id]`.
pub const RD_GUARD_STOCK_WAREHOUSE_EMPTY: &str = "commerce_rd_guard_stock_warehouse_empty";
const SQL_GUARD_STOCK_WAREHOUSE_EMPTY: &str = "NOT EXISTS(SELECT 1 FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND quantity_milli>0)";
const READ_GUARD_STOCK_WAREHOUSE_EMPTY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_STOCK_WAREHOUSE_EMPTY,
    sql: SQL_GUARD_STOCK_WAREHOUSE_EMPTY,
    bind_count: 1,
};

/// Native successor of the refund cash-account guard. The caller binds `[cash_account_id, company_id, chart_id, balance_account_id, billing_correction_id]`.
pub const RD_GUARD_REFUND_CASH_ACCOUNT: &str = "commerce_rd_guard_refund_cash_account";
const SQL_GUARD_REFUND_CASH_ACCOUNT: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\",\"chart_id\",\"company_id\",\"code\",\"name\",\"category\",\"parent_id\",\"currency\",\"is_control\",\"status\",\"version\",\"created_at\",\"updated_at\",\"control_kind\" FROM finance_accounts) finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND category='asset' AND status='active' AND id<>? AND (id=(SELECT cash_account_id FROM commerce_settings WHERE company_id=finance_accounts.company_id) OR (?::text IS NOT NULL AND control_kind='bank')))";
const READ_GUARD_REFUND_CASH_ACCOUNT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_REFUND_CASH_ACCOUNT,
    sql: SQL_GUARD_REFUND_CASH_ACCOUNT,
    bind_count: 5,
};

/// Native successor of the foreign-credit refund guard. The caller binds `[refund_id, base_outstanding_minor]`.
pub const RD_GUARD_REFUND_FOREIGN_CREDIT: &str = "commerce_rd_guard_refund_foreign_credit";
const SQL_GUARD_REFUND_FOREIGN_CREDIT: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"return_id\",\"invoice_id\",\"party_id\",\"direction\",\"currency\",\"chart_id\",\"balance_account_id\",\"amount_minor\",\"outstanding_minor\",\"status\",\"beneficiary_name\",\"beneficiary_account\",\"approval_reason\",\"created_by\",\"approved_by\",\"approved_at\",\"version\",\"created_at\",\"updated_at\",\"base_amount_minor\",\"base_outstanding_minor\",\"source_credit_journal_id\",\"billing_correction_id\" FROM finance_refund_obligations) o JOIN commerce_returns r ON r.id=o.return_id JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=o.source_credit_journal_id AND j.id=r.credit_journal_id AND j.company_id=o.company_id AND j.chart_id=o.chart_id WHERE o.id=? AND o.base_outstanding_minor=? AND j.status IN ('posted','reversed'))";
const READ_GUARD_REFUND_FOREIGN_CREDIT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_REFUND_FOREIGN_CREDIT,
    sql: SQL_GUARD_REFUND_FOREIGN_CREDIT,
    bind_count: 2,
};

/// Native successor of the Service refund cash owner-shape probe. The caller binds `[refund_id, company_id]`.
pub const RD_SERVICE_REFUND_CASH_OWNER_SHAPE: &str = "commerce_rd_service_refund_cash_owner_shape";
const SQL_SERVICE_REFUND_CASH_OWNER_SHAPE: &str = "SELECT 1 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"return_id\",\"invoice_id\",\"party_id\",\"direction\",\"currency\",\"chart_id\",\"balance_account_id\",\"amount_minor\",\"outstanding_minor\",\"status\",\"beneficiary_name\",\"beneficiary_account\",\"approval_reason\",\"created_by\",\"approved_by\",\"approved_at\",\"version\",\"created_at\",\"updated_at\",\"base_amount_minor\",\"base_outstanding_minor\",\"source_credit_journal_id\",\"billing_correction_id\" FROM finance_refund_obligations) refund\n JOIN commerce_returns returned ON returned.id=refund.return_id AND returned.company_id=refund.company_id\n JOIN commerce_orders sale ON sale.id=returned.order_id AND sale.company_id=refund.company_id AND sale.kind='sales'\n JOIN commerce_fulfillments fulfilled ON fulfilled.id=returned.fulfillment_id AND fulfilled.order_id=sale.id\n WHERE refund.id=? AND refund.company_id=? AND refund.billing_correction_id IS NULL AND refund.direction='outgoing' AND refund.branch_id IS NULL AND refund.department_id IS NULL\n AND returned.kind='customer_return' AND returned.branch_id IS NULL AND sale.branch_id IS NULL AND sale.department_id IS NULL AND sale.warehouse_id IS NULL AND fulfilled.completion_kind='service' AND fulfilled.journal_id IS NULL\n AND NOT EXISTS(SELECT 1 FROM commerce_settings configured WHERE configured.company_id=refund.company_id)";
const READ_SERVICE_REFUND_CASH_OWNER_SHAPE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SERVICE_REFUND_CASH_OWNER_SHAPE,
        sql: SQL_SERVICE_REFUND_CASH_OWNER_SHAPE,
        bind_count: 2,
    };
/// Native successor of the Finance billing-correction open-return probe. The
/// caller binds `[invoice_id]`.
pub const RD_BILLING_CORRECTION_EXTERNAL_CREDIT: &str =
    "commerce_rd_billing_correction_external_credit";
const SQL_BILLING_CORRECTION_EXTERNAL_CREDIT: &str = "SELECT 1 FROM commerce_returns WHERE invoice_id=? AND status IN ('requested','approved','posted')";
const READ_BILLING_CORRECTION_EXTERNAL_CREDIT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_BILLING_CORRECTION_EXTERNAL_CREDIT,
        sql: SQL_BILLING_CORRECTION_EXTERNAL_CREDIT,
        bind_count: 1,
    };

/// Native successor of the POS full active-warehouses read. The caller binds
/// `[company_id, branch_id, branch_id]`; both branch positions stay distinct.
pub const RD_POS_WAREHOUSES_ALL: &str = "commerce_rd_pos_warehouses_all";
const SQL_POS_WAREHOUSES_ALL: &str = "SELECT * FROM commerce_warehouses WHERE company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?) ORDER BY name";
const READ_POS_WAREHOUSES_ALL: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POS_WAREHOUSES_ALL,
    sql: SQL_POS_WAREHOUSES_ALL,
    bind_count: 3,
};

/// Native successor of the POS warehouse point read. The caller binds
/// `[warehouse_id, company_id]`; branch scoping stays with the caller,
/// byte-exact with the retired literal.
pub const RD_POS_WAREHOUSE_BY_ID_ACTIVE: &str = "commerce_rd_pos_warehouse_by_id_active";
const SQL_POS_WAREHOUSE_BY_ID_ACTIVE: &str =
    "SELECT * FROM commerce_warehouses WHERE id=? AND status='active' AND company_id=?";
const READ_POS_WAREHOUSE_BY_ID_ACTIVE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POS_WAREHOUSE_BY_ID_ACTIVE,
    sql: SQL_POS_WAREHOUSE_BY_ID_ACTIVE,
    bind_count: 2,
};

/// Native successor of the POS active-product count read. The caller binds
/// `[company_id, branch_id, branch_id]`; both branch positions stay distinct
/// and the three closed POS projection joins stay byte-exact.
pub const RD_POS_ACTIVE_PRODUCT_COUNT: &str = "commerce_rd_pos_active_product_count";
const SQL_POS_ACTIVE_PRODUCT_COUNT: &str = "SELECT COUNT(DISTINCT p.id)::int count FROM commerce_products p JOIN (SELECT \"product_id\",\"company_id\",\"barcode\",\"category\",\"kind\",\"station\",\"recipe_json\",\"modifiers_json\",\"tax_inclusive\",\"version\",\"enabled\",\"image_id\" FROM pos_catalog) c ON c.product_id=p.id AND c.enabled=true JOIN (SELECT \"register_id\",\"product_id\",\"enabled\" FROM pos_register_catalog) rc ON rc.product_id=p.id AND rc.enabled=true JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"warehouse_id\",\"name\",\"mode\",\"active\",\"version\" FROM pos_registers) r ON r.id=rc.register_id WHERE p.company_id=? AND p.status='active' AND r.active=true AND (?::text IS NULL OR r.branch_id=?)";
const READ_POS_ACTIVE_PRODUCT_COUNT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POS_ACTIVE_PRODUCT_COUNT,
    sql: SQL_POS_ACTIVE_PRODUCT_COUNT,
    bind_count: 3,
};

/// Native successor of the existing Manufacturing posting confirmation-image
/// read. The caller binds `[company_id]`; the owner table and `s` alias stay
/// byte-exact.
pub const RD_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE: &str =
    "commerce_rd_mfg_existing_posting_confirmation_image";
const SQL_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE: &str = "SELECT to_jsonb(s)::text image FROM commerce_mfg_existing_posting_confirmations s WHERE company_id=?";
const READ_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE,
        sql: SQL_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE,
        bind_count: 1,
    };

/// Native successor of the sales delivery-notification line read. The caller
/// binds `[fulfillment_id]`; the three-table owner-local join and ordinal order
/// stay byte-exact.
pub const RD_SALES_NOTIFICATION_LINES: &str = "commerce_rd_sales_notification_lines";
const SQL_SALES_NOTIFICATION_LINES: &str = "SELECT p.sku,fl.quantity_milli,p.unit FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id JOIN commerce_products p ON p.id=ol.product_id WHERE fl.fulfillment_id=? ORDER BY ol.ordinal";
const READ_SALES_NOTIFICATION_LINES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_NOTIFICATION_LINES,
    sql: SQL_SALES_NOTIFICATION_LINES,
    bind_count: 1,
};

/// Native successor of the purchase-control order-target source read. The
/// caller binds `[order_id]`.
pub const RD_PURCHASE_CONTROL_ORDER: &str = "commerce_rd_purchase_control_order";
const SQL_PURCHASE_CONTROL_ORDER: &str = "SELECT DISTINCT o.id,o.kind,o.company_id,o.branch_id,o.department_id FROM commerce_orders o WHERE o.id=?";
const READ_PURCHASE_CONTROL_ORDER: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PURCHASE_CONTROL_ORDER,
    sql: SQL_PURCHASE_CONTROL_ORDER,
    bind_count: 1,
};

/// Native successor of the purchase-control invoice-target source read. The
/// caller binds `[invoice_id]`; the fulfillment join stays in the owner plan.
pub const RD_PURCHASE_CONTROL_INVOICE: &str = "commerce_rd_purchase_control_invoice";
const SQL_PURCHASE_CONTROL_INVOICE: &str = "SELECT DISTINCT o.id,o.kind,o.company_id,o.branch_id,o.department_id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id WHERE f.invoice_id=?";
const READ_PURCHASE_CONTROL_INVOICE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PURCHASE_CONTROL_INVOICE,
    sql: SQL_PURCHASE_CONTROL_INVOICE,
    bind_count: 1,
};

/// Native successor of the return-line stock witness on an order page. The
/// caller binds `[order_id, company_id, branch_id, branch_id, department_id,
/// department_id]` in exactly that order.
pub const RD_PURCHASE_CONTROL_RETURN_LINES: &str = "commerce_rd_purchase_control_return_lines";
const SQL_PURCHASE_CONTROL_RETURN_LINES: &str = "SELECT r.id,EXISTS(SELECT 1 FROM commerce_return_lines rl JOIN commerce_fulfillment_lines fl ON fl.id=rl.fulfillment_line_id JOIN commerce_order_lines ol ON ol.id=fl.order_line_id WHERE rl.return_id=r.id AND ol.item_type!='service') has_stock FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id WHERE o.id=? AND o.company_id=? AND (? IS NULL OR o.branch_id=?) AND (? IS NULL OR o.department_id=?)";
const READ_PURCHASE_CONTROL_RETURN_LINES: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_PURCHASE_CONTROL_RETURN_LINES,
        sql: SQL_PURCHASE_CONTROL_RETURN_LINES,
        bind_count: 6,
    };

/// Native successor of the initial-count active-warehouse choice read. The
/// caller binds `[company_id, branch_id, branch_id]` and keeps the `name,id`
/// order.
pub const RD_INITIAL_COUNT_WAREHOUSES: &str = "commerce_rd_initial_count_warehouses";
const SQL_INITIAL_COUNT_WAREHOUSES: &str = "SELECT id,name,branch_id FROM commerce_warehouses WHERE company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?) ORDER BY name,id";
const READ_INITIAL_COUNT_WAREHOUSES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_INITIAL_COUNT_WAREHOUSES,
    sql: SQL_INITIAL_COUNT_WAREHOUSES,
    bind_count: 3,
};

/// Native successor of the initial-count stock-product detail read. The caller
/// binds `[product_id, company_id]`.
pub const RD_INITIAL_COUNT_STOCK_PRODUCT: &str = "commerce_rd_initial_count_stock_product";
const SQL_INITIAL_COUNT_STOCK_PRODUCT: &str = "SELECT * FROM commerce_products WHERE id=? AND company_id=? AND status='active' AND item_type='stock'";
const READ_INITIAL_COUNT_STOCK_PRODUCT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_INITIAL_COUNT_STOCK_PRODUCT,
    sql: SQL_INITIAL_COUNT_STOCK_PRODUCT,
    bind_count: 2,
};

/// Native successor of the PMS active-product options read. The caller binds
/// `[company_id]`.
pub const RD_PMS_PRODUCT_OPTIONS: &str = "commerce_rd_pms_product_options";
const SQL_PMS_PRODUCT_OPTIONS: &str =
    "SELECT id,name FROM commerce_products WHERE company_id=? AND status='active'";
const READ_PMS_PRODUCT_OPTIONS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PMS_PRODUCT_OPTIONS,
    sql: SQL_PMS_PRODUCT_OPTIONS,
    bind_count: 1,
};

/// Native successor of the PMS branch-scoped warehouse id probe. The caller
/// binds `[warehouse_id, company_id, branch_id]`.
pub const RD_PMS_WAREHOUSE_ID: &str = "commerce_rd_pms_warehouse_id";
const SQL_PMS_WAREHOUSE_ID: &str = "SELECT id FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND status='active'";
const READ_PMS_WAREHOUSE_ID: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PMS_WAREHOUSE_ID,
    sql: SQL_PMS_WAREHOUSE_ID,
    bind_count: 3,
};

/// Native successor of the PMS product/warehouse scope witness. The caller
/// binds `[warehouse_id, product_id, company_id, branch_id]`.
pub const RD_PMS_PRODUCT_WAREHOUSE_SCOPE: &str = "commerce_rd_pms_product_warehouse_scope";
const SQL_PMS_PRODUCT_WAREHOUSE_SCOPE: &str = "SELECT 1 FROM commerce_products p JOIN commerce_warehouses w ON w.id=? WHERE p.id=? AND p.company_id=? AND w.company_id=p.company_id AND w.branch_id=? AND p.status='active' AND w.status='active'";
const READ_PMS_PRODUCT_WAREHOUSE_SCOPE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PMS_PRODUCT_WAREHOUSE_SCOPE,
    sql: SQL_PMS_PRODUCT_WAREHOUSE_SCOPE,
    bind_count: 4,
};

/// Native successor of the attachment product source image. The caller binds
/// `[product_id, company_id]`; the `p` alias stays in the retired literal.
pub const RD_ATTACHMENT_PRODUCT_IMAGE: &str = "commerce_rd_attachment_product_image";
const SQL_ATTACHMENT_PRODUCT_IMAGE: &str =
    "SELECT to_jsonb(p)::text image FROM commerce_products p WHERE p.id=? AND p.company_id=?";
const READ_ATTACHMENT_PRODUCT_IMAGE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_ATTACHMENT_PRODUCT_IMAGE,
    sql: SQL_ATTACHMENT_PRODUCT_IMAGE,
    bind_count: 2,
};

/// Native evidence plan for the sales-orders metric. Optional query, cursor
/// and record selectors are NULL-safe fixed bind positions, so every live
/// variant of the retired builder is one owner-authored statement.
pub const RD_EXEC_SALES_ORDERS_EVIDENCE: &str = "commerce_rd_exec_sales_orders_evidence";
const SQL_EXEC_SALES_ORDERS_EVIDENCE: &str = "SELECT o.id,o.number,o.order_date,o.updated_at,o.currency,o.subtotal_minor::text subtotal_minor,o.tax_minor::text tax_minor,(o.subtotal_minor::numeric+o.tax_minor::numeric)::text total_minor,o.state status,o.version,(o.approved_by IS NOT NULL) prior_approval FROM commerce_orders o WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales' AND o.state IN ('confirmed','partially_fulfilled','fulfilled') AND o.order_date BETWEEN ? AND ? AND o.currency=? AND (?::text IS NULL OR position(lower(?) in lower(o.number))>0) AND (?::text IS NULL OR (o.order_date,o.id)<(?,?)) AND (?::text IS NULL OR o.id=?) ORDER BY o.order_date DESC,o.id DESC LIMIT ?";
const READ_EXEC_SALES_ORDERS_EVIDENCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_EXEC_SALES_ORDERS_EVIDENCE,
    sql: SQL_EXEC_SALES_ORDERS_EVIDENCE,
    bind_count: 16,
};

/// Native evidence plan for the sales-cancellations metric.
pub const RD_EXEC_SALES_CANCELLATIONS_EVIDENCE: &str =
    "commerce_rd_exec_sales_cancellations_evidence";
const SQL_EXEC_SALES_CANCELLATIONS_EVIDENCE: &str = "SELECT o.id,o.number,o.order_date,o.updated_at,o.currency,o.subtotal_minor::text subtotal_minor,o.tax_minor::text tax_minor,(o.subtotal_minor::numeric+o.tax_minor::numeric)::text total_minor,o.state status,o.version,(o.approved_by IS NOT NULL) prior_approval FROM commerce_orders o WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales' AND o.state='cancelled' AND o.updated_at>=? AND o.updated_at<? AND (?::text IS NULL OR position(lower(?) in lower(o.number))>0) AND (?::text IS NULL OR (o.updated_at,o.id)<(?,?)) AND (?::text IS NULL OR o.id=?) ORDER BY o.updated_at DESC,o.id DESC LIMIT ?";
const READ_EXEC_SALES_CANCELLATIONS_EVIDENCE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_SALES_CANCELLATIONS_EVIDENCE,
        sql: SQL_EXEC_SALES_CANCELLATIONS_EVIDENCE,
        bind_count: 15,
    };

/// Native evidence plan for the sales-cancellation-value metric.
pub const RD_EXEC_SALES_CANCELLATION_VALUE_EVIDENCE: &str =
    "commerce_rd_exec_sales_cancellation_value_evidence";
const SQL_EXEC_SALES_CANCELLATION_VALUE_EVIDENCE: &str = "SELECT o.id,o.number,o.order_date,o.updated_at,o.currency,o.subtotal_minor::text subtotal_minor,o.tax_minor::text tax_minor,(o.subtotal_minor::numeric+o.tax_minor::numeric)::text total_minor,o.state status,o.version,(o.approved_by IS NOT NULL) prior_approval FROM commerce_orders o WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales' AND o.state='cancelled' AND o.updated_at>=? AND o.updated_at<? AND o.approved_by IS NOT NULL AND o.currency=? AND (?::text IS NULL OR position(lower(?) in lower(o.number))>0) AND (?::text IS NULL OR (o.updated_at,o.id)<(?,?)) AND (?::text IS NULL OR o.id=?) ORDER BY o.updated_at DESC,o.id DESC LIMIT ?";
const READ_EXEC_SALES_CANCELLATION_VALUE_EVIDENCE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_SALES_CANCELLATION_VALUE_EVIDENCE,
        sql: SQL_EXEC_SALES_CANCELLATION_VALUE_EVIDENCE,
        bind_count: 16,
    };

/// Native evidence plan for the sales-fulfillment-rate metric.
pub const RD_EXEC_SALES_FULFILLMENT_EVIDENCE: &str = "commerce_rd_exec_sales_fulfillment_evidence";
const SQL_EXEC_SALES_FULFILLMENT_EVIDENCE: &str = "SELECT o.id,o.number,o.order_date,o.state status,o.version FROM commerce_orders o WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales' AND o.state IN ('confirmed','partially_fulfilled','fulfilled') AND o.order_date BETWEEN ? AND ? AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id) AND (?::text IS NULL OR position(lower(?) in lower(o.number))>0) AND (?::text IS NULL OR (o.order_date,o.id)<(?,?)) AND (?::text IS NULL OR o.id=?) ORDER BY o.order_date DESC,o.id DESC LIMIT ?";
const READ_EXEC_SALES_FULFILLMENT_EVIDENCE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_SALES_FULFILLMENT_EVIDENCE,
        sql: SQL_EXEC_SALES_FULFILLMENT_EVIDENCE,
        bind_count: 15,
    };

/// Native successor of the attachment-policy purchase-receipt descriptor read.
pub const RD_POLICY_PURCHASE_RECEIPT: &str = "commerce_rd_policy_purchase_receipt";
const SQL_POLICY_PURCHASE_RECEIPT: &str = "SELECT o.company_id,o.branch_id,o.department_id,o.version FROM commerce_orders o WHERE o.id=? AND o.company_id=? AND o.kind='purchase'";
const READ_POLICY_PURCHASE_RECEIPT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POLICY_PURCHASE_RECEIPT,
    sql: SQL_POLICY_PURCHASE_RECEIPT,
    bind_count: 2,
};

/// Native successor of the attachment-policy fulfillment descriptor read.
pub const RD_POLICY_FULFILLMENT: &str = "commerce_rd_policy_fulfillment";
const SQL_POLICY_FULFILLMENT: &str = "SELECT o.company_id,o.branch_id,NULL::text department_id,o.kind,f.version FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=?";
const READ_POLICY_FULFILLMENT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POLICY_FULFILLMENT,
    sql: SQL_POLICY_FULFILLMENT,
    bind_count: 2,
};

/// Native successor of the attachment-policy product descriptor read.
pub const RD_POLICY_PRODUCT: &str = "commerce_rd_policy_product";
const SQL_POLICY_PRODUCT: &str = "SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM commerce_products WHERE id=? AND company_id=?";
const READ_POLICY_PRODUCT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POLICY_PRODUCT,
    sql: SQL_POLICY_PRODUCT,
    bind_count: 2,
};

/// Native successor of the Commerce posting-prerequisite state witness. The
/// caller binds `[company_id]` five times, once per owner-local predicate.
pub const RD_POSTING_PREREQUISITE_STATE: &str = "commerce_rd_posting_prerequisite_state";
const SQL_POSTING_PREREQUISITE_STATE: &str = "SELECT EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=?) configured, EXISTS(SELECT 1 FROM commerce_orders WHERE company_id=?) OR EXISTS(SELECT 1 FROM commerce_stock_moves m JOIN commerce_warehouses w ON w.id=m.warehouse_id WHERE w.company_id=?) OR EXISTS(SELECT 1 FROM commerce_stock s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=? AND (s.quantity_milli<>0 OR s.value_minor<>0)) OR EXISTS(SELECT 1 FROM commerce_goods_valuations WHERE company_id=?) history";
const READ_POSTING_PREREQUISITE_STATE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POSTING_PREREQUISITE_STATE,
    sql: SQL_POSTING_PREREQUISITE_STATE,
    bind_count: 5,
};

/// Native successor of the inventory-attachment warehouse image read. The
/// caller binds `[company_id, warehouse_ids_json]`.
pub const RD_INVENTORY_ATTACHMENT_WAREHOUSES: &str = "commerce_rd_inventory_attachment_warehouses";
const SQL_INVENTORY_ATTACHMENT_WAREHOUSES: &str = "SELECT jsonb_agg(to_jsonb(w) ORDER BY w.id)::text image FROM commerce_warehouses w WHERE w.company_id=? AND w.id IN(SELECT jsonb_array_elements_text(?::jsonb))";
const READ_INVENTORY_ATTACHMENT_WAREHOUSES: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_INVENTORY_ATTACHMENT_WAREHOUSES,
        sql: SQL_INVENTORY_ATTACHMENT_WAREHOUSES,
        bind_count: 2,
    };

/// Native successor of the inventory-attachment product image read.
pub const RD_INVENTORY_ATTACHMENT_PRODUCTS: &str = "commerce_rd_inventory_attachment_products";
const SQL_INVENTORY_ATTACHMENT_PRODUCTS: &str = "SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id)::text image FROM commerce_products p WHERE p.company_id=? AND p.id IN(SELECT jsonb_array_elements_text(?::jsonb))";
const READ_INVENTORY_ATTACHMENT_PRODUCTS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_INVENTORY_ATTACHMENT_PRODUCTS,
        sql: SQL_INVENTORY_ATTACHMENT_PRODUCTS,
        bind_count: 2,
    };

/// Native successor of the inventory-attachment stock image read.
pub const RD_INVENTORY_ATTACHMENT_STOCK: &str = "commerce_rd_inventory_attachment_stock";
const SQL_INVENTORY_ATTACHMENT_STOCK: &str = "SELECT jsonb_agg(to_jsonb(s) ORDER BY s.warehouse_id,s.product_id)::text image FROM commerce_stock s JOIN commerce_warehouses w ON w.id=s.warehouse_id AND w.company_id=? JOIN commerce_products p ON p.id=s.product_id AND p.company_id=w.company_id WHERE w.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND p.id IN(SELECT jsonb_array_elements_text(?::jsonb))";
const READ_INVENTORY_ATTACHMENT_STOCK: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_INVENTORY_ATTACHMENT_STOCK,
    sql: SQL_INVENTORY_ATTACHMENT_STOCK,
    bind_count: 3,
};

/// Native successor of the inventory-attachment purchase receipt image read.
pub const RD_INVENTORY_ATTACHMENT_RECEIPT: &str = "commerce_rd_inventory_attachment_receipt";
const SQL_INVENTORY_ATTACHMENT_RECEIPT: &str = "SELECT jsonb_build_object('receipt',to_jsonb(f),'order',to_jsonb(o),'warehouse',to_jsonb(w),'lines',(SELECT jsonb_agg(jsonb_build_object('line',to_jsonb(fl),'orderLine',to_jsonb(ol),'product',to_jsonb(product)) ORDER BY fl.id) FROM commerce_fulfillment_lines fl LEFT JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id LEFT JOIN commerce_products product ON product.id=ol.product_id AND product.company_id=o.company_id WHERE fl.fulfillment_id=f.id))::text image,f.journal_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id AND o.company_id=? AND o.kind='purchase' LEFT JOIN commerce_warehouses w ON w.id=o.warehouse_id AND w.company_id=o.company_id WHERE f.id=?";
const READ_INVENTORY_ATTACHMENT_RECEIPT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_INVENTORY_ATTACHMENT_RECEIPT,
        sql: SQL_INVENTORY_ATTACHMENT_RECEIPT,
        bind_count: 2,
    };

/// Native successor of the workspace-record Commerce order existence probe.
/// The caller binds `[order_id]`; the workspace/module authority is resolved
/// by the caller before this owner read runs.
pub const RD_WORKSPACE_ORDER_EXISTS: &str = "commerce_rd_workspace_order_exists";
const SQL_WORKSPACE_ORDER_EXISTS: &str = "SELECT 1 FROM commerce_orders WHERE id=?";
const READ_WORKSPACE_ORDER_EXISTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_WORKSPACE_ORDER_EXISTS,
    sql: SQL_WORKSPACE_ORDER_EXISTS,
    bind_count: 1,
};

/// Native successor of the order-read source-id lookup. The caller binds
/// `[source_id]`.
pub const RD_ORDER_BY_SOURCE_ID: &str = "commerce_rd_order_by_source_id";
const SQL_ORDER_BY_SOURCE_ID: &str =
    "SELECT id,number FROM commerce_orders WHERE source_id=? AND company_id=?";
const READ_ORDER_BY_SOURCE_ID: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_ORDER_BY_SOURCE_ID,
    sql: SQL_ORDER_BY_SOURCE_ID,
    bind_count: 2,
};

/// Native successor of the r16 order-line point read. The caller binds
/// `[line_id, order_id]`.
pub const RD_ORDER_LINE_BY_ORDER: &str = "commerce_rd_order_line_by_order";
const SQL_ORDER_LINE_BY_ORDER: &str =
    "SELECT * FROM commerce_order_lines WHERE id=? AND order_id=?";
const READ_ORDER_LINE_BY_ORDER: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_ORDER_LINE_BY_ORDER,
    sql: SQL_ORDER_LINE_BY_ORDER,
    bind_count: 2,
};

/// Native successor of the Commerce order-read adjunct. The caller binds one `[id]`.
pub const RD_ORDER_READ_HISTORY: &str = "commerce_rd_order_read_history";
const SQL_RD_ORDER_READ_HISTORY: &str = "SELECT a.action,a.actor_id,COALESCE((SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p WHERE p.user_id=a.actor_id),a.actor_id) actor_name,a.created_at,a.record_version FROM (SELECT \"id\",\"command_id\",\"actor_id\",\"assignment_id\",\"action\",\"record_type\",\"record_id\",\"record_version\",\"purpose\",\"created_at\",\"authority_json\" FROM audit_events) a WHERE a.record_id=? ORDER BY a.created_at DESC LIMIT 50";
const READ_RD_ORDER_READ_HISTORY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_ORDER_READ_HISTORY,
    sql: SQL_RD_ORDER_READ_HISTORY,
    bind_count: 1,
};

/// Native successor of the Commerce order-read adjunct. The caller binds one `[id]`.
pub const RD_ORDER_READ_FULFILLMENT_EVIDENCE: &str = "commerce_rd_order_read_fulfillment_evidence";
const SQL_RD_ORDER_READ_FULFILLMENT_EVIDENCE: &str = "SELECT e.fulfillment_id,a.id attachment_id,a.original_name,a.media_type,a.bytes,a.checksum_sha256 FROM commerce_fulfillment_evidence e JOIN (SELECT \"id\",\"upload_id\",\"owner_type\",\"owner_id\",\"purpose\",\"object_key\",\"revision\",\"original_name\",\"media_type\",\"bytes\",\"checksum_sha256\",\"created_by\",\"legal_hold\",\"created_at\",\"revoked_at\",\"company_id\",\"detected_media_type\",\"source_state\",\"scanned_at\",\"scanner_definition_at\",\"preview_object_key\",\"preview_media_type\",\"preview_checksum_sha256\",\"preview_bytes\",\"destroyed_at\",\"legacy_sanitized_only\" FROM attachments) a ON a.id=e.attachment_id AND a.revoked_at IS NULL JOIN commerce_fulfillments f ON f.id=e.fulfillment_id WHERE f.order_id=? ORDER BY e.linked_at,e.attachment_id";
const READ_RD_ORDER_READ_FULFILLMENT_EVIDENCE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ORDER_READ_FULFILLMENT_EVIDENCE,
        sql: SQL_RD_ORDER_READ_FULFILLMENT_EVIDENCE,
        bind_count: 1,
    };

/// Native successor of the Commerce order-read adjunct. The caller binds one `[id]`.
pub const RD_ORDER_READ_CUSTOMER_NOTIFICATIONS: &str =
    "commerce_rd_order_read_customer_notifications";
const SQL_RD_ORDER_READ_CUSTOMER_NOTIFICATIONS: &str = "SELECT * FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"order_id\",\"fulfillment_id\",\"party_id\",\"party_version\",\"recipient_email\",\"subject\",\"body_text\",\"adapter\",\"status\",\"version\",\"attempts\",\"next_attempt_at\",\"lease_until\",\"provider_message_id\",\"sent_at\",\"last_error\",\"created_by\",\"created_at\",\"updated_at\" FROM commerce_customer_notifications) commerce_customer_notifications WHERE order_id=? ORDER BY created_at DESC,id";
const READ_RD_ORDER_READ_CUSTOMER_NOTIFICATIONS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ORDER_READ_CUSTOMER_NOTIFICATIONS,
        sql: SQL_RD_ORDER_READ_CUSTOMER_NOTIFICATIONS,
        bind_count: 1,
    };

/// Native successor of the Commerce order-read adjunct. The caller binds one `[id]`.
pub const RD_ORDER_READ_NOTIFICATION_SETTINGS: &str =
    "commerce_rd_order_read_notification_settings";
const SQL_RD_ORDER_READ_NOTIFICATION_SETTINGS: &str = "SELECT * FROM (SELECT \"company_id\",\"adapter\",\"version\",\"updated_by\",\"updated_at\" FROM commerce_customer_notification_settings) commerce_customer_notification_settings WHERE company_id=?";
const READ_RD_ORDER_READ_NOTIFICATION_SETTINGS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ORDER_READ_NOTIFICATION_SETTINGS,
        sql: SQL_RD_ORDER_READ_NOTIFICATION_SETTINGS,
        bind_count: 1,
    };

/// Native successor of the r16 fulfillment-line source read. The caller binds
/// `[line_id, fulfillment_id]`.
pub const RD_FULFILLMENT_LINE_SOURCE: &str = "commerce_rd_fulfillment_line_source";
const SQL_FULFILLMENT_LINE_SOURCE: &str = "SELECT fl.*,ol.product_id,ol.item_type,p.tracking_mode FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id JOIN commerce_products p ON p.id=ol.product_id WHERE fl.id=? AND fl.fulfillment_id=?";
const READ_FULFILLMENT_LINE_SOURCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FULFILLMENT_LINE_SOURCE,
    sql: SQL_FULFILLMENT_LINE_SOURCE,
    bind_count: 2,
};

/// Native successor of the r16 prior-return totals read. The caller binds
/// `[fulfillment_line_id]`.
pub const RD_RETURN_FULFILLMENT_LINE_TOTALS: &str = "commerce_rd_return_fulfillment_line_totals";
const SQL_RETURN_FULFILLMENT_LINE_TOTALS: &str = "SELECT COALESCE(SUM(rl.quantity_milli),0)::bigint quantity,COALESCE(SUM(rl.value_minor),0)::bigint value,COALESCE(SUM(rl.subtotal_minor),0)::bigint subtotal,COALESCE(SUM(rl.tax_minor),0)::bigint tax,COALESCE(SUM(rl.expected_subtotal_minor),0)::bigint expected_subtotal FROM commerce_return_lines rl JOIN commerce_returns r ON r.id=rl.return_id WHERE rl.fulfillment_line_id=? AND r.status!='rejected'";
const READ_RETURN_FULFILLMENT_LINE_TOTALS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_RETURN_FULFILLMENT_LINE_TOTALS,
        sql: SQL_RETURN_FULFILLMENT_LINE_TOTALS,
        bind_count: 1,
    };

/// Native successor of the r16 prior return lot-allocation totals read. The
/// caller binds `[fulfillment_allocation_id]`.
pub const RD_RETURN_ALLOCATION_TOTALS: &str = "commerce_rd_return_allocation_totals";
const SQL_RETURN_ALLOCATION_TOTALS: &str = "SELECT COALESCE(SUM(a.quantity_milli),0)::bigint quantity,COALESCE(SUM(a.value_minor),0)::bigint value FROM commerce_return_lot_allocations a JOIN commerce_return_lines rl ON rl.id=a.return_line_id JOIN commerce_returns r ON r.id=rl.return_id WHERE a.fulfillment_allocation_id=? AND r.status!='rejected'";
const READ_RETURN_ALLOCATION_TOTALS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_RETURN_ALLOCATION_TOTALS,
    sql: SQL_RETURN_ALLOCATION_TOTALS,
    bind_count: 1,
};

/// Native successor of the r16 return-line evidence read. The caller binds
/// `[return_id]`.
pub const RD_RETURN_LINES_EVIDENCE: &str = "commerce_rd_return_lines_evidence";
const SQL_RETURN_LINES_EVIDENCE: &str = "SELECT rl.*,ol.item_type FROM commerce_return_lines rl JOIN commerce_fulfillment_lines fl ON fl.id=rl.fulfillment_line_id JOIN commerce_order_lines ol ON ol.id=fl.order_line_id WHERE rl.return_id=? ORDER BY rl.ordinal";
const READ_RETURN_LINES_EVIDENCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_RETURN_LINES_EVIDENCE,
    sql: SQL_RETURN_LINES_EVIDENCE,
    bind_count: 1,
};

/// Native successor of the r16 first-fulfillment-for-order read. The caller
/// binds `[order_id]`.
pub const RD_FULFILLMENT_BY_ORDER: &str = "commerce_rd_fulfillment_by_order";
const SQL_FULFILLMENT_BY_ORDER: &str =
    "SELECT id FROM commerce_fulfillments WHERE order_id=? LIMIT 1";
const READ_FULFILLMENT_BY_ORDER: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FULFILLMENT_BY_ORDER,
    sql: SQL_FULFILLMENT_BY_ORDER,
    bind_count: 1,
};

/// Native successor of the r16 order-line product read. The caller binds
/// `[line_id, order_id]`.
pub const RD_ORDER_LINE_PRODUCT: &str = "commerce_rd_order_line_product";
const SQL_ORDER_LINE_PRODUCT: &str = "SELECT l.*,p.tracking_mode,p.unit FROM commerce_order_lines l JOIN commerce_products p ON p.id=l.product_id WHERE l.id=? AND l.order_id=?";
const READ_ORDER_LINE_PRODUCT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_ORDER_LINE_PRODUCT,
    sql: SQL_ORDER_LINE_PRODUCT,
    bind_count: 2,
};

/// Native successor of the r16 per-order-line fulfillment totals read. The
/// caller binds `[order_line_id]`.
pub const RD_ORDER_LINE_FULFILLMENT_TOTALS: &str = "commerce_rd_order_line_fulfillment_totals";
const SQL_ORDER_LINE_FULFILLMENT_TOTALS: &str = "SELECT COALESCE(SUM(subtotal_minor),0)::bigint subtotal,COALESCE(SUM(tax_minor),0)::bigint tax FROM commerce_fulfillment_lines WHERE order_line_id=?";
const READ_ORDER_LINE_FULFILLMENT_TOTALS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ORDER_LINE_FULFILLMENT_TOTALS,
        sql: SQL_ORDER_LINE_FULFILLMENT_TOTALS,
        bind_count: 1,
    };

/// Native successor of the r16 fulfillment point read. The caller binds
/// `[fulfillment_id]`.
pub const RD_FULFILLMENT: &str = "commerce_rd_fulfillment";
const SQL_FULFILLMENT: &str = "SELECT f.* FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=?";
const READ_FULFILLMENT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FULFILLMENT,
    sql: SQL_FULFILLMENT,
    bind_count: 2,
};

/// Native successor of the r16 per-fulfillment totals read. The caller binds
/// `[fulfillment_id]`.
pub const RD_FULFILLMENT_TOTALS: &str = "commerce_rd_fulfillment_totals";
const SQL_FULFILLMENT_TOTALS: &str = "SELECT SUM(subtotal_minor)::bigint subtotal,SUM(tax_minor)::bigint tax FROM commerce_fulfillment_lines WHERE fulfillment_id=?";
const READ_FULFILLMENT_TOTALS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FULFILLMENT_TOTALS,
    sql: SQL_FULFILLMENT_TOTALS,
    bind_count: 1,
};

/// Native successor of the shared fulfillment order-id read. The caller binds
/// `[fulfillment_id, company_id]`.
pub const RD_FULFILLMENT_ORDER_ID: &str = "commerce_rd_fulfillment_order_id";
const SQL_FULFILLMENT_ORDER_ID: &str = "SELECT f.order_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=?";
const READ_FULFILLMENT_ORDER_ID: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FULFILLMENT_ORDER_ID,
    sql: SQL_FULFILLMENT_ORDER_ID,
    bind_count: 2,
};

/// Native successor of the r16 production active-product options read. The
/// caller binds `[company_id]`.
pub const RD_PRODUCTION_PRODUCTS: &str = "commerce_rd_production_products";
const SQL_PRODUCTION_PRODUCTS: &str = "SELECT id,sku,name FROM commerce_products WHERE company_id=? AND status='active' ORDER BY name";
const READ_PRODUCTION_PRODUCTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCTION_PRODUCTS,
    sql: SQL_PRODUCTION_PRODUCTS,
    bind_count: 1,
};

/// Native successor of the r16 production demand-source list read. The caller
/// binds `[company_id, branch_id, branch_id]`.
pub const RD_PRODUCTION_DEMAND_SOURCES: &str = "commerce_rd_production_demand_sources";
const SQL_PRODUCTION_DEMAND_SOURCES: &str = "SELECT o.id,o.number,o.version,o.due_date,l.product_id,l.quantity_milli-l.fulfilled_milli remaining_milli\n          FROM commerce_orders o JOIN commerce_order_lines l ON l.order_id=o.id WHERE o.company_id=? AND o.kind='sales'\n          AND o.state IN ('confirmed','partially_fulfilled') AND l.quantity_milli>l.fulfilled_milli AND (?::text IS NULL OR o.branch_id=?) ORDER BY o.due_date,o.number";
const READ_PRODUCTION_DEMAND_SOURCES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCTION_DEMAND_SOURCES,
    sql: SQL_PRODUCTION_DEMAND_SOURCES,
    bind_count: 3,
};

/// Native successor of the r16 production demand-source point read. The caller
/// binds `[order_id, company_id, warehouse_id, version, product_id]`.
pub const RD_PRODUCTION_DEMAND_SOURCE: &str = "commerce_rd_production_demand_source";
const SQL_PRODUCTION_DEMAND_SOURCE: &str = "SELECT o.id,o.version,l.quantity_milli-l.fulfilled_milli remaining_milli\n      FROM commerce_orders o JOIN commerce_order_lines l ON l.order_id=o.id WHERE o.id=? AND o.company_id=? AND o.warehouse_id=?\n      AND o.kind='sales' AND o.version=? AND o.state IN ('confirmed','partially_fulfilled') AND l.product_id=? AND l.quantity_milli>l.fulfilled_milli";
const READ_PRODUCTION_DEMAND_SOURCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCTION_DEMAND_SOURCE,
    sql: SQL_PRODUCTION_DEMAND_SOURCE,
    bind_count: 5,
};

/// Native successor of the r16 production incoming-supply read. The caller
/// binds `[company_id, warehouse_id, due_date, product_id]`.
pub const RD_PRODUCTION_INCOMING_SUPPLY: &str = "commerce_rd_production_incoming_supply";
const SQL_PRODUCTION_INCOMING_SUPPLY: &str = "SELECT o.id,o.version,o.due_date,l.quantity_milli-l.fulfilled_milli incoming_milli\n        FROM commerce_orders o JOIN commerce_order_lines l ON l.order_id=o.id WHERE o.company_id=? AND o.warehouse_id=? AND o.kind='purchase'\n        AND o.state IN ('confirmed','partially_fulfilled') AND o.due_date<=? AND l.product_id=? AND l.quantity_milli>l.fulfilled_milli ORDER BY o.due_date,o.id";
const READ_PRODUCTION_INCOMING_SUPPLY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCTION_INCOMING_SUPPLY,
    sql: SQL_PRODUCTION_INCOMING_SUPPLY,
    bind_count: 4,
};

/// Native successor of the r16 transfer active-warehouse options read. The
/// caller binds `[company_id]`.
pub const RD_TRANSFER_ACTIVE_WAREHOUSES: &str = "commerce_rd_transfer_active_warehouses";
const SQL_TRANSFER_ACTIVE_WAREHOUSES: &str = "SELECT id,name,branch_id FROM commerce_warehouses WHERE company_id=? AND status='active' ORDER BY name";
const READ_TRANSFER_ACTIVE_WAREHOUSES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_TRANSFER_ACTIVE_WAREHOUSES,
    sql: SQL_TRANSFER_ACTIVE_WAREHOUSES,
    bind_count: 1,
};

/// Native successor of the r16 flow-routing service-order witness. The caller
/// binds `[order_id, company_id]`.
pub const RD_FLOW_SERVICE_ORDER: &str = "commerce_rd_flow_service_order";
const SQL_FLOW_SERVICE_ORDER: &str = "SELECT 1 FROM commerce_order_lines l JOIN commerce_orders o ON o.id=l.order_id WHERE o.id=? AND o.company_id=? AND l.item_type='service' LIMIT 1";
const READ_FLOW_SERVICE_ORDER: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FLOW_SERVICE_ORDER,
    sql: SQL_FLOW_SERVICE_ORDER,
    bind_count: 2,
};

/// Native successor of the r16 flow-routing pending-fulfillment witness. The
/// caller binds `[order_id, company_id]`.
pub const RD_FLOW_FULFILLMENT_PENDING: &str = "commerce_rd_flow_fulfillment_pending";
const SQL_FLOW_FULFILLMENT_PENDING: &str =
    "SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.order_id=? AND o.company_id=? AND f.invoice_id IS NULL LIMIT 1";
const READ_FLOW_FULFILLMENT_PENDING: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FLOW_FULFILLMENT_PENDING,
    sql: SQL_FLOW_FULFILLMENT_PENDING,
    bind_count: 2,
};

/// Native successor of the flow-routing ready-fulfillment witness. The caller binds `[order_id, company_id]`.
pub const RD_FLOW_DEFINITIONS_READY: &str = "commerce_rd_flow_definitions_ready";
const SQL_FLOW_DEFINITIONS_READY: &str = "SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.order_id=? AND o.company_id=? AND f.invoice_id IS NULL AND (NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"match_id\",\"fulfillment_id\",\"captured_version\",\"active\" FROM procurement_bill_match_receipts) br WHERE br.fulfillment_id=f.id AND br.active=TRUE) OR EXISTS(SELECT 1 FROM (SELECT \"id\",\"match_id\",\"fulfillment_id\",\"captured_version\",\"active\" FROM procurement_bill_match_receipts) br JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"order_id\",\"fulfillment_id\",\"supplier_id\",\"currency\",\"chart_id\",\"clearing_account_id\",\"payable_account_id\",\"tax_account_id\",\"reference\",\"invoice_date\",\"due_date\",\"evidence\",\"expected_subtotal_minor\",\"subtotal_minor\",\"tax_minor\",\"quantity_matches\",\"variance_account_id\",\"reviewed_by\",\"review_reason\",\"invoice_id\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM procurement_bill_matches) m ON m.id=br.match_id WHERE br.fulfillment_id=f.id AND br.active=TRUE AND m.status='approved')) LIMIT 1";
const READ_FLOW_DEFINITIONS_READY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FLOW_DEFINITIONS_READY,
    sql: SQL_FLOW_DEFINITIONS_READY,
    bind_count: 2,
};

/// Native successor of the flow-routing draft/review stock-JL witness. The caller binds `[order_id, company_id]`.
pub const RD_FLOW_DEFINITIONS_STOCK_GL: &str = "commerce_rd_flow_definitions_stock_gl";
const SQL_FLOW_DEFINITIONS_STOCK_GL: &str = "SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=f.journal_id WHERE f.order_id=? AND o.company_id=? AND j.status IN ('draft','in_review') LIMIT 1";
const READ_FLOW_DEFINITIONS_STOCK_GL: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FLOW_DEFINITIONS_STOCK_GL,
    sql: SQL_FLOW_DEFINITIONS_STOCK_GL,
    bind_count: 2,
};

/// Native successor of the flow parent lookup shared by prepare and assign. The caller binds `[journal_id, company_id]`.
pub const RD_FLOW_PARENT: &str = "commerce_rd_flow_parent";
const SQL_FLOW_PARENT: &str = "SELECT f.order_id FROM commerce_fulfillments f JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=f.journal_id WHERE j.id=? AND j.company_id=?";
const READ_FLOW_PARENT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FLOW_PARENT,
    sql: SQL_FLOW_PARENT,
    bind_count: 2,
};
/// Native successor of the r32 operational-attachment purchase-order scope
/// read. The caller binds `[target_id, company_id]`.
pub const RD_ORDER_ATTACHMENT_PURCHASE: &str = "commerce_rd_order_attachment_purchase";
const SQL_ORDER_ATTACHMENT_PURCHASE: &str = "SELECT company_id,branch_id,department_id,version,state FROM commerce_orders WHERE id=? AND company_id=? AND kind='purchase'";
const READ_ORDER_ATTACHMENT_PURCHASE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_ORDER_ATTACHMENT_PURCHASE,
    sql: SQL_ORDER_ATTACHMENT_PURCHASE,
    bind_count: 2,
};

/// Native successor of the r32 operational-attachment quote/sales scope read.
/// The caller binds `[target_id, company_id]`.
pub const RD_ORDER_ATTACHMENT_QUOTE_SALES: &str = "commerce_rd_order_attachment_quote_sales";
const SQL_ORDER_ATTACHMENT_QUOTE_SALES: &str = "SELECT company_id,branch_id,department_id,version FROM commerce_orders WHERE id=? AND company_id=? AND kind IN ('quote','sales')";
const READ_ORDER_ATTACHMENT_QUOTE_SALES: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ORDER_ATTACHMENT_QUOTE_SALES,
        sql: SQL_ORDER_ATTACHMENT_QUOTE_SALES,
        bind_count: 2,
    };

/// Native successor of the r32 attachment-policy sales-delivery scope read.
/// The caller binds `[target_id, company_id]`.
pub const RD_POLICY_SALES_DELIVERY: &str = "commerce_rd_policy_sales_delivery";
const SQL_POLICY_SALES_DELIVERY: &str = "SELECT company_id,branch_id,department_id,version FROM commerce_orders WHERE id=? AND company_id=? AND kind='sales'";
const READ_POLICY_SALES_DELIVERY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POLICY_SALES_DELIVERY,
    sql: SQL_POLICY_SALES_DELIVERY,
    bind_count: 2,
};

/// Native successor of the r32 attachment-policy purchase-order scope read.
/// The caller binds `[target_id, company_id]`.
pub const RD_POLICY_PURCHASE_ORDER: &str = "commerce_rd_policy_purchase_order";
const SQL_POLICY_PURCHASE_ORDER: &str = "SELECT company_id,branch_id,department_id,version FROM commerce_orders WHERE id=? AND company_id=? AND kind='purchase'";
const READ_POLICY_PURCHASE_ORDER: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POLICY_PURCHASE_ORDER,
    sql: SQL_POLICY_PURCHASE_ORDER,
    bind_count: 2,
};

/// Native successor of the r32 ecommerce current-fulfillment witness. The
/// caller binds `[fulfillment_id, order_id, version]`.
pub const RD_FULFILLMENT_CURRENT: &str = "commerce_rd_fulfillment_current";
const SQL_FULFILLMENT_CURRENT: &str =
    "SELECT 1 FROM commerce_fulfillments WHERE id=? AND order_id=? AND version=?";
const READ_FULFILLMENT_CURRENT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FULFILLMENT_CURRENT,
    sql: SQL_FULFILLMENT_CURRENT,
    bind_count: 3,
};

/// Native successor of the r32 purchase-boundary return stock-line witness. The
/// caller binds `[return_id]`.
pub const RD_RETURN_STOCK_LINES: &str = "commerce_rd_return_stock_lines";
const SQL_RETURN_STOCK_LINES: &str = "SELECT 1 FROM commerce_return_lines r JOIN commerce_fulfillment_lines f ON f.id=r.fulfillment_line_id JOIN commerce_order_lines l ON l.id=f.order_line_id WHERE r.return_id=? AND l.item_type!='service' LIMIT 1";
const READ_RETURN_STOCK_LINES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_RETURN_STOCK_LINES,
    sql: SQL_RETURN_STOCK_LINES,
    bind_count: 1,
};

/// Native successor of the r32 Finance tax-register return-version read. The
/// caller binds `[return_id, company_id]`.
pub const RD_RETURN_VERSION_BY_COMPANY: &str = "commerce_rd_return_version_by_company";
const SQL_RETURN_VERSION_BY_COMPANY: &str =
    "SELECT version FROM commerce_returns WHERE id=? AND company_id=?";
const READ_RETURN_VERSION_BY_COMPANY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_RETURN_VERSION_BY_COMPANY,
    sql: SQL_RETURN_VERSION_BY_COMPANY,
    bind_count: 2,
};

/// Native successor of the r32 workflow order state/version read. The caller
/// binds `[company_id, order_id]`.
pub const RD_ORDER_STATE_VERSION: &str = "commerce_rd_order_state_version";
const SQL_ORDER_STATE_VERSION: &str =
    "SELECT state,version FROM commerce_orders WHERE company_id=? AND id=?";
const READ_ORDER_STATE_VERSION: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_ORDER_STATE_VERSION,
    sql: SQL_ORDER_STATE_VERSION,
    bind_count: 2,
};

/// Native successor of the r32 Sales service product source image. The caller
/// binds `[product_id, company_id]`.
pub const RD_PRODUCT_SOURCE_IMAGE: &str = "commerce_rd_product_source_image";
const SQL_PRODUCT_SOURCE_IMAGE: &str =
    "SELECT to_jsonb(p)::text source FROM commerce_products p WHERE id=? AND company_id=?";
const READ_PRODUCT_SOURCE_IMAGE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCT_SOURCE_IMAGE,
    sql: SQL_PRODUCT_SOURCE_IMAGE,
    bind_count: 2,
};

/// Native successor of the r32 Sales service product-create receipt source.
/// The caller binds `[command_id, record_id, actor_id, company_id]`.
pub const RD_PRODUCT_CREATE_RECEIPT: &str = "commerce_rd_product_create_receipt";
const SQL_PRODUCT_CREATE_RECEIPT: &str = "SELECT to_jsonb(r)::text source FROM command_receipts r WHERE command_id=? AND operation='commerce.products.create' AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
const READ_PRODUCT_CREATE_RECEIPT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCT_CREATE_RECEIPT,
    sql: SQL_PRODUCT_CREATE_RECEIPT,
    bind_count: 4,
};

/// Native successor of the r32 Sales service product list. The caller binds
/// `[company_id]`.
pub const RD_SERVICE_PRODUCTS: &str = "commerce_rd_service_products";
const SQL_SERVICE_PRODUCTS: &str = "SELECT id,sku,name,unit,price_minor, tax_bps,status,version FROM commerce_products WHERE company_id=? AND item_type='service' AND tracking_mode='none' ORDER BY sku,id";
const READ_SERVICE_PRODUCTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SERVICE_PRODUCTS,
    sql: SQL_SERVICE_PRODUCTS,
    bind_count: 1,
};

/// Native successor of the r32 attachment fulfillment/order version guard. The
/// caller binds `[fulfillment_id, company_id, version]`.
pub const RD_GUARD_FULFILLMENT_ORDER_VERSION: &str = "commerce_rd_guard_fulfillment_order_version";
const SQL_GUARD_FULFILLMENT_ORDER_VERSION: &str = "EXISTS(SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=? AND f.version=?)";
const READ_GUARD_FULFILLMENT_ORDER_VERSION: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_FULFILLMENT_ORDER_VERSION,
        sql: SQL_GUARD_FULFILLMENT_ORDER_VERSION,
        bind_count: 3,
    };

/// Native successor of the attachment owner version guard. The caller binds
/// `[record_id, company_id, version]`.
pub const RD_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION: &str =
    "commerce_rd_guard_attachment_purchase_order_version";
const SQL_READ_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION: &str = "EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=? AND kind='purchase')";
const READ_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION,
        sql: SQL_READ_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION,
        bind_count: 3,
    };

/// Native successor of the attachment owner version guard. The caller binds
/// `[record_id, company_id, version]`.
pub const RD_GUARD_ATTACHMENT_PRODUCT_VERSION: &str =
    "commerce_rd_guard_attachment_product_version";
const SQL_READ_GUARD_ATTACHMENT_PRODUCT_VERSION: &str =
    "EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND version=?)";
const READ_GUARD_ATTACHMENT_PRODUCT_VERSION: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ATTACHMENT_PRODUCT_VERSION,
        sql: SQL_READ_GUARD_ATTACHMENT_PRODUCT_VERSION,
        bind_count: 3,
    };

/// Native successor of the attachment owner version guard. The caller binds
/// `[record_id, company_id, version]`.
pub const RD_GUARD_ATTACHMENT_ORDER_VERSION: &str = "commerce_rd_guard_attachment_order_version";
const SQL_READ_GUARD_ATTACHMENT_ORDER_VERSION: &str =
    "EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=?)";
const READ_GUARD_ATTACHMENT_ORDER_VERSION: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ATTACHMENT_ORDER_VERSION,
        sql: SQL_READ_GUARD_ATTACHMENT_ORDER_VERSION,
        bind_count: 3,
    };

/// Native successor of the attachment owner version guard. The caller binds
/// `[record_id, company_id, version]`.
pub const RD_GUARD_ATTACHMENT_RETURN_VERSION: &str = "commerce_rd_guard_attachment_return_version";
const SQL_READ_GUARD_ATTACHMENT_RETURN_VERSION: &str =
    "EXISTS(SELECT 1 FROM commerce_returns WHERE id=? AND company_id=? AND version=?)";
const READ_GUARD_ATTACHMENT_RETURN_VERSION: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ATTACHMENT_RETURN_VERSION,
        sql: SQL_READ_GUARD_ATTACHMENT_RETURN_VERSION,
        bind_count: 3,
    };

/// Native successor of the sales order work rows read. The caller binds
/// `[company_id, branch_id, branch_id, department_id, department_id]`.
pub const RD_SALES_ORDER_WORK_ROWS: &str = "commerce_rd_sales_order_work_rows";
const SQL_RD_SALES_ORDER_WORK_ROWS: &str = r#"SELECT o.*,p.name customer_name FROM commerce_orders o JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind IN ('quote','sales') AND o.state NOT IN ('fulfilled','converted','cancelled') ORDER BY o.due_date,o.id"#;
const READ_SALES_ORDER_WORK_ROWS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_ORDER_WORK_ROWS,
    sql: SQL_RD_SALES_ORDER_WORK_ROWS,
    bind_count: 5,
};

/// Native successor of the sales delivery notification facts read. The caller
/// binds `[fulfillment_id, company_id, branch_id, branch_id, department_id,
/// department_id]`.
pub const RD_SALES_DELIVERY_NOTIFICATION_FACTS: &str =
    "commerce_rd_sales_delivery_notification_facts";
const SQL_RD_SALES_DELIVERY_NOTIFICATION_FACTS: &str = r#"SELECT f.id fulfillment_id,f.version fulfillment_version,f.number fulfillment_number,f.fulfillment_date,o.id order_id,o.number order_number,o.branch_id,o.department_id,p.id party_id,p.name party_name,p.version party_version,p.notification_email,p.notification_consent,ns.adapter,ns.version settings_version FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=o.party_id LEFT JOIN (SELECT "company_id","adapter","version","updated_by","updated_at" FROM commerce_customer_notification_settings) ns ON ns.company_id=o.company_id WHERE f.id=? AND o.kind='sales' AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?)"#;
const READ_SALES_DELIVERY_NOTIFICATION_FACTS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SALES_DELIVERY_NOTIFICATION_FACTS,
        sql: SQL_RD_SALES_DELIVERY_NOTIFICATION_FACTS,
        bind_count: 6,
    };

/// Native successor of the commerce order page read. The caller binds
/// `[company_id, branch_id, branch_id, department_id, department_id, kinds]`.
pub const RD_COMMERCE_ORDERS_PAGE: &str = "commerce_rd_commerce_orders_page";
const SQL_RD_COMMERCE_ORDERS_PAGE: &str = r#"SELECT o.*,p.name party_name FROM commerce_orders o JOIN finance_parties p ON p.id=o.party_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND (o.kind = ANY(string_to_array(?::text,','))) ORDER BY o.created_at DESC LIMIT 250"#;
const READ_COMMERCE_ORDERS_PAGE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_COMMERCE_ORDERS_PAGE,
    sql: SQL_RD_COMMERCE_ORDERS_PAGE,
    bind_count: 6,
};

/// Native successor of the Commerce pages orders list read. The caller binds
/// `[company_id, branch_id, branch_id, department_id, department_id, kind,
/// search, search, status, status, start_date, start_date, end_date,
/// end_date]`; the bare `finance_parties` join stays byte-exact with the
/// retired literal (see `RD_COMMERCE_ORDERS_PAGE`).
pub const RD_ORDERS_PAGE_ROWS: &str = "commerce_rd_orders_page_rows";
const SQL_ORDERS_PAGE_ROWS: &str = r#"SELECT o.*,p.name party_name,o.created_at::text page_key FROM commerce_orders o JOIN finance_parties p ON p.id=o.party_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind=? AND (?='' OR strpos(lower(o.number||' '||p.name||' '||o.state),lower(?))>0) AND (?='' OR o.state=?) AND (?='' OR o.order_date>=?) AND (?='' OR o.order_date<=?)"#;
const READ_ORDERS_PAGE_ROWS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_ORDERS_PAGE_ROWS,
    sql: SQL_ORDERS_PAGE_ROWS,
    bind_count: 14,
};

/// Native successor of the employee-request order link read.
pub const RD_EMPLOYEE_REQUEST_ORDER: &str = "commerce_rd_employee_request_order";
const SQL_RD_EMPLOYEE_REQUEST_ORDER: &str = r#"SELECT r.id FROM (SELECT "id","company_id","branch_id","department_id","kind","category","title","description","location","impact","needed_date","items_json","currency","requester_user_id","created_by","parent_request_id","state","team_id","assignee_user_id","routing_json","approval_json","blocked_reason","resolution","purchase_order_id","handover_json","version","evidence_version","created_at","updated_at","engagement_id" FROM employee_requests) r WHERE r.company_id=? AND (r.purchase_order_id=? OR EXISTS(SELECT 1 FROM (SELECT "request_id","order_id","rfq_id","request_version","request_evidence_version","linked_by","created_at" FROM procurement_request_orders) l WHERE l.request_id=r.id AND l.order_id=?))"#;
const READ_EMPLOYEE_REQUEST_ORDER: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_EMPLOYEE_REQUEST_ORDER,
    sql: SQL_RD_EMPLOYEE_REQUEST_ORDER,
    bind_count: 3,
};

/// Native successor of the r32 planning confirmed-order version guard. The
/// caller binds `[order_id, company_id, version]`.
pub const RD_GUARD_ORDER_CONFIRMED_VERSION: &str = "commerce_rd_guard_order_confirmed_version";
const SQL_GUARD_ORDER_CONFIRMED_VERSION: &str = "EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=? AND state IN ('confirmed','partially_fulfilled'))";
const READ_GUARD_ORDER_CONFIRMED_VERSION: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ORDER_CONFIRMED_VERSION,
        sql: SQL_GUARD_ORDER_CONFIRMED_VERSION,
        bind_count: 3,
    };

/// Native successor of the r32 purchase-boundary conversion source guard. The
/// caller binds `[order_id, company_id, source_id]`.
pub const RD_GUARD_SALES_SOURCE_ORDER: &str = "commerce_rd_guard_sales_source_order";
const SQL_GUARD_SALES_SOURCE_ORDER: &str = "EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND source_id=? AND kind='sales')";
const READ_GUARD_SALES_SOURCE_ORDER: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_SALES_SOURCE_ORDER,
    sql: SQL_GUARD_SALES_SOURCE_ORDER,
    bind_count: 3,
};

/// Native successor of the r32 return-credit capacity guard. The caller binds
/// `[invoice_id, return_id, expected_total]`.
pub const RD_GUARD_RETURN_CREDIT_CAPACITY: &str = "commerce_rd_guard_return_credit_capacity";
const SQL_GUARD_RETURN_CREDIT_CAPACITY: &str = "COALESCE((SELECT SUM(r.total_minor) FROM commerce_returns r WHERE r.invoice_id=? AND r.id<>? AND r.status IN ('approved','posted')),0)=?";
const READ_GUARD_RETURN_CREDIT_CAPACITY: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_RETURN_CREDIT_CAPACITY,
        sql: SQL_GUARD_RETURN_CREDIT_CAPACITY,
        bind_count: 3,
    };

/// Native successor of the r32 Finance tax-register return-version guard. The
/// caller binds `[return_id, company_id, version]`.
pub const RD_GUARD_RETURN_VERSION: &str = "commerce_rd_guard_return_version";
const SQL_GUARD_RETURN_VERSION: &str =
    "EXISTS(SELECT 1 FROM commerce_returns WHERE id=? AND company_id=? AND version=?)";
const READ_GUARD_RETURN_VERSION: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_RETURN_VERSION,
    sql: SQL_GUARD_RETURN_VERSION,
    bind_count: 3,
};

/// Native successor of the Commerce posting receipt replay probe. The caller
/// binds `[command_id, operation, actor_id, company_id]`.
pub const RD_POSTING_RECEIPT: &str = "commerce_rd_posting_receipt";
const SQL_POSTING_RECEIPT: &str = "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
const READ_POSTING_RECEIPT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POSTING_RECEIPT,
    sql: SQL_POSTING_RECEIPT,
    bind_count: 4,
};

/// Native successor of the record-scoped Commerce posting receipt replay
/// probe. The caller binds `[command_id, operation, record_id, actor_id,
/// company_id]`.
pub const RD_POSTING_RECEIPT_RECORD: &str = "commerce_rd_posting_receipt_record";
const SQL_POSTING_RECEIPT_RECORD: &str = "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
const READ_POSTING_RECEIPT_RECORD: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POSTING_RECEIPT_RECORD,
    sql: SQL_POSTING_RECEIPT_RECORD,
    bind_count: 5,
};

/// Native successor of the Manufacturing initialization receipt probe. The
/// caller binds `[record_id, company_id]`.
pub const RD_MFG_INITIALIZED_RECEIPT: &str = "commerce_rd_mfg_initialized_receipt";
const SQL_MFG_INITIALIZED_RECEIPT: &str = "SELECT 1 FROM command_receipts WHERE operation='commerce.manufacturing-posting-setup.initialize' AND record_id=? AND authority_json::jsonb->>'companyId'=?";
const READ_MFG_INITIALIZED_RECEIPT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_MFG_INITIALIZED_RECEIPT,
    sql: SQL_MFG_INITIALIZED_RECEIPT,
    bind_count: 2,
};

/// Native successor of the generic purchased-command receipt read. The caller
/// binds `[command_id, actor_id, company_id]`.
pub const RD_COMMAND_RECEIPT: &str = "commerce_rd_command_receipt";
const SQL_COMMAND_RECEIPT: &str = "SELECT operation,record_id FROM command_receipts WHERE command_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
const READ_COMMAND_RECEIPT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_COMMAND_RECEIPT,
    sql: SQL_COMMAND_RECEIPT,
    bind_count: 3,
};

/// Native successor of the Flow assignment receipt replay probe. The caller
/// binds `[command_id, record_id, actor_id, company_id]`.
pub const RD_FLOW_ASSIGN_RECEIPT: &str = "commerce_rd_flow_assign_receipt";
const SQL_FLOW_ASSIGN_RECEIPT: &str = "SELECT 1 FROM command_receipts WHERE command_id=? AND operation='flow.assign' AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
const READ_FLOW_ASSIGN_RECEIPT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_FLOW_ASSIGN_RECEIPT,
    sql: SQL_FLOW_ASSIGN_RECEIPT,
    bind_count: 4,
};

/// Native successor of the posting-setup history probe. The caller binds
/// `[company_id]` four times, once per owner-local predicate.
pub const RD_POSTING_HISTORY_STATE: &str = "commerce_rd_posting_history_state";
const SQL_POSTING_HISTORY_STATE: &str = "SELECT EXISTS(SELECT 1 FROM commerce_orders WHERE company_id=?) OR EXISTS(SELECT 1 FROM commerce_stock_moves m JOIN commerce_warehouses w ON w.id=m.warehouse_id WHERE w.company_id=?) OR EXISTS(SELECT 1 FROM commerce_stock s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=? AND (s.quantity_milli<>0 OR s.value_minor<>0)) OR EXISTS(SELECT 1 FROM commerce_goods_valuations WHERE company_id=?) history";
const READ_POSTING_HISTORY_STATE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POSTING_HISTORY_STATE,
    sql: SQL_POSTING_HISTORY_STATE,
    bind_count: 4,
};

/// Native successor of the posting-absence guard. The caller binds
/// `[company_id]`.
pub const RD_GUARD_POSTING_ABSENT: &str = "commerce_rd_guard_posting_absent";
const SQL_GUARD_POSTING_ABSENT: &str =
    "NOT EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=?)";
const READ_GUARD_POSTING_ABSENT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_POSTING_ABSENT,
    sql: SQL_GUARD_POSTING_ABSENT,
    bind_count: 1,
};

/// Native successor of the fixed Commerce→Inventory stock rowset. The caller
/// binds `[warehouse_id, product_id]`.
pub const RD_STOCK_BY_WAREHOUSE_PRODUCT: &str = "commerce_rd_stock_by_warehouse_product";
const SQL_STOCK_BY_WAREHOUSE_PRODUCT: &str = r#"SELECT * FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=?"#;
const READ_STOCK_BY_WAREHOUSE_PRODUCT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_STOCK_BY_WAREHOUSE_PRODUCT,
    sql: SQL_STOCK_BY_WAREHOUSE_PRODUCT,
    bind_count: 2,
};

/// The Service refund source relation is one owner-authored projection. The
/// four closed read/guard statements below embed the same text; keeping the
/// literal once stops the owner contract from drifting between wrappers.
macro_rules! service_refund_cash_sql {
    ($sources:literal) => {
        #[cfg(test)]
        const SQL_SERVICE_REFUND_CASH_SOURCES: &str = $sources;
        const SQL_SERVICE_REFUND_CASH_ACCOUNTS: &str = concat!(
            "SELECT account_id id,code,name FROM (",
            $sources,
            ") source WHERE source.company_id=? AND source.obligation_id=? ORDER BY code"
        );
        const SQL_SERVICE_REFUND_CASH_SOURCE: &str = concat!(
            "SELECT image FROM (",
            $sources,
            ") source WHERE source.company_id=? AND source.obligation_id=? AND source.account_id=?"
        );
        const SQL_GUARD_SERVICE_REFUND_CASH_SOURCE: &str = concat!(
            "(SELECT image FROM (",
            $sources,
            ") original WHERE original.company_id=? AND original.obligation_id=? AND original.account_id=?)=?"
        );
    };
}
service_refund_cash_sql!(
    r#"SELECT refund.id obligation_id,refund.company_id,account.id account_id,account.code,account.name,
 jsonb_agg(jsonb_build_array(receipt.image,to_jsonb(account),to_jsonb(chart),to_jsonb(returned),to_jsonb(sale),to_jsonb(fulfilled),to_jsonb(primary_completion),to_jsonb(invoiced),
 jsonb_build_array(refund.id,refund.company_id,refund.return_id,refund.invoice_id,refund.party_id,refund.direction,refund.currency,refund.chart_id,refund.balance_account_id,refund.amount_minor,refund.base_amount_minor,refund.source_credit_journal_id),
 (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) line WHERE line.journal_id=receipt.journal_id)) ORDER BY receipt.id)::text image
 FROM (SELECT "id","company_id","branch_id","department_id","return_id","invoice_id","party_id","direction","currency","chart_id","balance_account_id","amount_minor","outstanding_minor","status","beneficiary_name","beneficiary_account","approval_reason","created_by","approved_by","approved_at","version","created_at","updated_at","base_amount_minor","base_outstanding_minor","source_credit_journal_id","billing_correction_id" FROM finance_refund_obligations) refund
 JOIN commerce_returns returned ON returned.id=refund.return_id AND returned.company_id=refund.company_id AND returned.invoice_id=refund.invoice_id AND returned.credit_journal_id=refund.source_credit_journal_id
 JOIN commerce_orders sale ON sale.id=returned.order_id AND sale.company_id=refund.company_id AND sale.kind='sales' AND sale.party_id=refund.party_id AND sale.currency=refund.currency
 JOIN commerce_fulfillments fulfilled ON fulfilled.id=returned.fulfillment_id AND fulfilled.order_id=sale.id AND fulfilled.invoice_id=refund.invoice_id
 JOIN (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices) invoice ON invoice.id=refund.invoice_id AND invoice.company_id=refund.company_id AND invoice.party_id=refund.party_id AND invoice.kind='receivable' AND invoice.currency=refund.currency AND invoice.debit_account_id=refund.balance_account_id AND invoice.source_type='commerce_fulfillment'
 JOIN commerce_fulfillments primary_completion ON primary_completion.id=invoice.source_id AND primary_completion.order_id=sale.id AND primary_completion.invoice_id=invoice.id AND primary_completion.completion_kind='service' AND primary_completion.journal_id IS NULL
 JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) invoiced ON invoiced.id=invoice.journal_id AND invoiced.company_id=refund.company_id AND invoiced.chart_id=refund.chart_id AND invoiced.currency=refund.currency AND invoiced.status='posted' AND invoiced.source_type='invoice' AND invoiced.source_id=invoice.id
 JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) customer ON customer.id=refund.party_id AND customer.company_id=refund.company_id AND customer.kind='customer' AND customer.person_id IS NULL
 JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) credit ON credit.id=refund.source_credit_journal_id AND credit.company_id=refund.company_id AND credit.chart_id=refund.chart_id AND credit.currency=refund.currency AND credit.status='posted' AND credit.source_type='credit_note' AND credit.source_id=returned.id
 JOIN (SELECT p.id,p.company_id,p.party_id,p.currency,p.amount_minor,p.bank_account,p.journal_id,p.created_by,p.status,invoice.id invoice_id,
 jsonb_build_array(to_jsonb(receipt),to_jsonb(created),to_jsonb(allocation),
 jsonb_build_array(p.id,p.company_id,p.party_id,p.kind,p.currency,p.amount_minor,p.bank_account,p.journal_id,p.created_by,p.created_at),
 jsonb_build_array(invoice.id,invoice.company_id,invoice.party_id,invoice.kind,invoice.currency,invoice.total_minor,invoice.source_type,invoice.source_id))::text image
 FROM finance_payments p JOIN finance_customer_receipts receipt ON receipt.payment_id=p.id AND receipt.company_id=p.company_id AND receipt.currency=p.currency AND receipt.amount_minor=p.amount_minor AND receipt.issued_by=p.created_by
 JOIN finance_allocations allocation ON allocation.payment_id=p.id AND allocation.company_id=p.company_id AND allocation.amount_minor=p.amount_minor
 JOIN finance_invoices invoice ON invoice.id=allocation.invoice_id AND invoice.company_id=p.company_id AND invoice.party_id=p.party_id AND invoice.currency=p.currency AND invoice.kind='receivable'
 JOIN command_receipts created ON created.record_id=invoice.id AND created.operation='commerce.invoice.settle' AND created.actor_id=p.created_by AND created.authority_json::jsonb->>'companyId'=p.company_id AND created.result_json::jsonb->>'paymentId'=p.id
 JOIN finance_journals journal ON journal.id=p.journal_id AND journal.company_id=p.company_id AND journal.source_type='commerce_payment' AND journal.source_id=p.id AND journal.currency=p.currency AND journal.status IN ('posted','reversed')
 JOIN finance_financial_events captured ON captured.journal_id=journal.id AND captured.company_id=p.company_id AND captured.source_type='commerce_payment' AND captured.source_id=p.id AND captured.legacy_snapshot=0
 JOIN money_transaction_snapshots money ON money.company_id=p.company_id AND money.source_type='finance_payment' AND money.source_id=p.id AND money.amount_kind='settled' AND money.currency=p.currency AND money.currency_scale=2 AND money.amount_units=p.amount_minor
 WHERE p.kind='receipt' AND p.amount_minor>0 AND ((p.status='settled' AND journal.status='posted') OR (p.status='voided' AND journal.status='reversed'))
 AND receipt.snapshot_json::jsonb->>'paymentId'=p.id AND receipt.snapshot_json::jsonb->>'journalId'=p.journal_id
 AND jsonb_array_length(receipt.snapshot_json::jsonb->'allocations')=1
 AND receipt.snapshot_json::jsonb->'allocations' @> jsonb_build_array(jsonb_build_object('invoiceId',invoice.id,'amountMinor',allocation.amount_minor::text))
 AND captured.evidence_json::jsonb->'lines'=(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM finance_journal_lines line WHERE line.journal_id=journal.id)
 AND NOT EXISTS(SELECT 1 FROM finance_allocations other WHERE other.payment_id=p.id AND other.id<>allocation.id)) receipt ON receipt.company_id=refund.company_id AND receipt.invoice_id=invoice.id AND receipt.party_id=refund.party_id AND receipt.currency=refund.currency AND receipt.status='settled'
 JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) received ON received.id=receipt.journal_id AND received.company_id=refund.company_id AND received.chart_id=refund.chart_id AND received.currency=refund.currency AND received.status='posted'
 JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) account ON account.id=receipt.bank_account AND account.company_id=refund.company_id AND account.chart_id=refund.chart_id AND account.currency=refund.currency AND account.category='asset' AND account.control_kind='bank' AND account.status='active' AND account.id<>refund.balance_account_id
 JOIN (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) chart ON chart.id=refund.chart_id AND chart.company_id=refund.company_id AND chart.status='active'
 WHERE refund.billing_correction_id IS NULL AND refund.direction='outgoing' AND refund.branch_id IS NULL AND refund.department_id IS NULL
 AND returned.kind='customer_return' AND returned.status='posted' AND returned.branch_id IS NULL AND returned.stock_journal_id IS NULL AND returned.goods_fx_journal_id IS NULL AND returned.refund_minor=refund.amount_minor AND returned.base_refund_minor=refund.base_amount_minor
 AND sale.branch_id IS NULL AND sale.department_id IS NULL AND sale.warehouse_id IS NULL AND fulfilled.completion_kind='service' AND fulfilled.journal_id IS NULL
 AND NOT EXISTS(SELECT 1 FROM commerce_settings configured WHERE configured.company_id=refund.company_id)
 AND EXISTS(SELECT 1 FROM commerce_fulfillment_lines actual JOIN commerce_order_lines line ON line.id=actual.order_line_id AND line.order_id=sale.id WHERE actual.fulfillment_id=fulfilled.id AND line.item_type='service')
 AND NOT EXISTS(SELECT 1 FROM commerce_fulfillment_lines actual LEFT JOIN commerce_order_lines line ON line.id=actual.order_line_id AND line.order_id=sale.id WHERE actual.fulfillment_id=fulfilled.id AND line.item_type IS DISTINCT FROM 'service')
 AND (SELECT count(*) FROM (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) line WHERE line.journal_id=received.id)=2
 AND EXISTS(SELECT 1 FROM (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) line WHERE line.journal_id=received.id AND line.account_id=account.id AND line.debit_minor=receipt.amount_minor AND line.credit_minor=0)
 AND EXISTS(SELECT 1 FROM (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) line WHERE line.journal_id=received.id AND line.account_id=refund.balance_account_id AND line.credit_minor=receipt.amount_minor AND line.debit_minor=0)
 GROUP BY refund.id,refund.company_id,account.id,account.code,account.name"#
);

/// Native successor of the Service refund cash-account list. The caller binds
/// `[company_id, obligation_id]`.
pub const RD_SERVICE_REFUND_CASH_ACCOUNTS: &str = "commerce_rd_service_refund_cash_accounts";
const READ_SERVICE_REFUND_CASH_ACCOUNTS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SERVICE_REFUND_CASH_ACCOUNTS,
        sql: SQL_SERVICE_REFUND_CASH_ACCOUNTS,
        bind_count: 2,
    };

/// Native successor of the ordinary refund cash-account list. The caller binds
/// `[company_id, chart_id, balance_account_id, billing_correction_id]`.
pub const RD_REFUND_CASH_ACCOUNTS: &str = "commerce_rd_refund_cash_accounts";
const SQL_REFUND_CASH_ACCOUNTS: &str = r#"SELECT id,code,name FROM (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) finance_accounts WHERE company_id=? AND chart_id=? AND status='active' AND category='asset' AND id<>? AND (id=(SELECT cash_account_id FROM commerce_settings WHERE company_id=finance_accounts.company_id) OR (?::text IS NOT NULL AND control_kind='bank')) ORDER BY code"#;
const READ_REFUND_CASH_ACCOUNTS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_REFUND_CASH_ACCOUNTS,
    sql: SQL_REFUND_CASH_ACCOUNTS,
    bind_count: 4,
};

/// Native successor of the Service refund source-image read. The caller binds
/// `[company_id, obligation_id, cash_account_id]`.
pub const RD_SERVICE_REFUND_CASH_SOURCE: &str = "commerce_rd_service_refund_cash_source";
const READ_SERVICE_REFUND_CASH_SOURCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SERVICE_REFUND_CASH_SOURCE,
    sql: SQL_SERVICE_REFUND_CASH_SOURCE,
    bind_count: 3,
};

/// Native authority for the Service refund source-image guard. The caller binds
/// `[company_id, obligation_id, cash_account_id, image]`.
pub const RD_GUARD_SERVICE_REFUND_CASH_SOURCE: &str =
    "commerce_rd_guard_service_refund_cash_source";
const READ_GUARD_SERVICE_REFUND_CASH_SOURCE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_SERVICE_REFUND_CASH_SOURCE,
        sql: SQL_GUARD_SERVICE_REFUND_CASH_SOURCE,
        bind_count: 4,
    };

// --- read-tail follow-up batch: closed renderers and fixed source rowsets ---

/// Caller binds 9 positional values.
pub const RD_RECORD_SOURCE_ORDER: &str = "commerce_rd_record_source_order";
const SQL_RECORD_SOURCE_ORDER: &str = r#"SELECT s.id,s.company_id,s.branch_id,s.department_id department_id,s.version,s.number title,s.state status FROM commerce_orders s WHERE s.id=? AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id))"#;
const READ_RECORD_SOURCE_ORDER: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_RECORD_SOURCE_ORDER,
    sql: SQL_RECORD_SOURCE_ORDER,
    bind_count: 9,
};

/// Caller binds 10 positional values.
pub const RD_GUARD_RECORD_SOURCE_ORDER: &str = "commerce_rd_guard_record_source_order";
const SQL_GUARD_RECORD_SOURCE_ORDER: &str = r#"EXISTS(SELECT 1 FROM commerce_orders s WHERE s.id=? AND s.company_id=? AND s.version=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)))"#;
const READ_GUARD_RECORD_SOURCE_ORDER: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_RECORD_SOURCE_ORDER,
    sql: SQL_GUARD_RECORD_SOURCE_ORDER,
    bind_count: 10,
};

/// Caller binds 2 positional values.
pub const RD_MASTER_PRODUCT_SOURCE: &str = "commerce_rd_master_product_source";
const SQL_MASTER_PRODUCT_SOURCE: &str = r#"SELECT to_jsonb(master)::text source FROM commerce_products master WHERE id=? AND company_id=? "#;
const READ_MASTER_PRODUCT_SOURCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_MASTER_PRODUCT_SOURCE,
    sql: SQL_MASTER_PRODUCT_SOURCE,
    bind_count: 2,
};

/// Caller binds 4 positional values.
pub const RD_MASTER_WAREHOUSE_SOURCE: &str = "commerce_rd_master_warehouse_source";
const SQL_MASTER_WAREHOUSE_SOURCE: &str = r#"SELECT to_jsonb(master)::text source FROM commerce_warehouses master WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)"#;
const READ_MASTER_WAREHOUSE_SOURCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_MASTER_WAREHOUSE_SOURCE,
    sql: SQL_MASTER_WAREHOUSE_SOURCE,
    bind_count: 4,
};

/// Caller binds 1 positional values.
pub const RD_WORK_REFERENCE_ORDERS: &str = "commerce_rd_work_reference_orders";
const SQL_WORK_REFERENCE_ORDERS: &str =
    r#"SELECT * FROM commerce_orders WHERE company_id=? ORDER BY updated_at DESC"#;
const READ_WORK_REFERENCE_ORDERS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_WORK_REFERENCE_ORDERS,
    sql: SQL_WORK_REFERENCE_ORDERS,
    bind_count: 1,
};

/// Caller binds 3 positional values.
pub const RD_GUARD_MFG_INVENTORY_MAPPING: &str = "commerce_rd_guard_mfg_inventory_mapping";
const SQL_GUARD_MFG_INVENTORY_MAPPING: &str = r#"EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=? AND chart_id=? AND inventory_account_id=?)"#;
const READ_GUARD_MFG_INVENTORY_MAPPING: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_MFG_INVENTORY_MAPPING,
    sql: SQL_GUARD_MFG_INVENTORY_MAPPING,
    bind_count: 3,
};

/// Caller binds 3 positional values.
pub const RD_GUARD_MFG_FUNCTIONAL_CURRENCY: &str = "commerce_rd_guard_mfg_functional_currency";
const SQL_GUARD_MFG_FUNCTIONAL_CURRENCY: &str = r#"EXISTS(SELECT 1 FROM commerce_settings s JOIN finance_charts c ON c.id=s.chart_id WHERE s.company_id=? AND s.chart_id=? AND c.base_currency='THB' AND s.inventory_account_id=?)"#;
const READ_GUARD_MFG_FUNCTIONAL_CURRENCY: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_MFG_FUNCTIONAL_CURRENCY,
        sql: SQL_GUARD_MFG_FUNCTIONAL_CURRENCY,
        bind_count: 3,
    };

/// Caller binds 2 positional values.
pub const RD_INVOICE_GOODS_CARRYING: &str = "commerce_rd_invoice_goods_carrying";
const SQL_INVOICE_GOODS_CARRYING: &str =
    r#"SELECT * FROM commerce_invoice_goods_carrying WHERE invoice_id=? AND company_id=?"#;
const READ_INVOICE_GOODS_CARRYING: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_INVOICE_GOODS_CARRYING,
    sql: SQL_INVOICE_GOODS_CARRYING,
    bind_count: 2,
};

/// Caller binds 11 positional values.
pub const RD_GUARD_INVOICE_GOODS_CARRYING: &str = "commerce_rd_guard_invoice_goods_carrying";
const SQL_GUARD_INVOICE_GOODS_CARRYING: &str = r#"EXISTS(SELECT 1 FROM commerce_fulfillments f
      JOIN commerce_fulfillment_lines l ON l.fulfillment_id=f.id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=f.journal_id
      WHERE f.id=? AND f.invoice_id=? AND f.version=? AND j.id=? AND j.version=? AND j.status='posted'
      AND l.id=? AND l.quantity_milli=? AND l.value_minor=? AND l.subtotal_minor=? AND l.tax_minor=?
      AND l.stock_currency IS NOT DISTINCT FROM ?::text)"#;
const READ_GUARD_INVOICE_GOODS_CARRYING: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_INVOICE_GOODS_CARRYING,
        sql: SQL_GUARD_INVOICE_GOODS_CARRYING,
        bind_count: 11,
    };

/// Caller binds 1 positional values.
pub const RD_WORK_FULFILLMENTS_ROWS: &str = "commerce_rd_work_fulfillments_rows";
const SQL_WORK_FULFILLMENTS_ROWS: &str = r#"SELECT f.id,f.order_id,f.invoice_id,j.status journal_status,
      (NOT EXISTS(SELECT 1 FROM (SELECT "id","match_id","fulfillment_id","captured_version","active" FROM procurement_bill_match_receipts) br WHERE br.fulfillment_id=f.id AND br.active=TRUE)
       OR EXISTS(SELECT 1 FROM (SELECT "id","match_id","fulfillment_id","captured_version","active" FROM procurement_bill_match_receipts) br JOIN (SELECT "id","company_id","branch_id","department_id","order_id","fulfillment_id","supplier_id","currency","chart_id","clearing_account_id","payable_account_id","tax_account_id","reference","invoice_date","due_date","evidence","expected_subtotal_minor","subtotal_minor","tax_minor","quantity_matches","variance_account_id","reviewed_by","review_reason","invoice_id","status","version","created_by","created_at","updated_at" FROM procurement_bill_matches) m ON m.id=br.match_id WHERE br.fulfillment_id=f.id AND br.active=TRUE AND m.status='approved')) ready
      FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id
      LEFT JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=f.journal_id WHERE o.company_id=?"#;
const READ_WORK_FULFILLMENTS_ROWS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_WORK_FULFILLMENTS_ROWS,
    sql: SQL_WORK_FULFILLMENTS_ROWS,
    bind_count: 1,
};

/// Caller binds 10 positional values.
pub const RD_QUALITY_ORIGIN_ROW: &str = "commerce_rd_quality_origin_row";
const SQL_QUALITY_ORIGIN_ROW: &str = r#"SELECT kind,owner_id,source_id,quantity_milli,value_minor FROM (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
 FROM inventory_fulfillment_lot_allocations a JOIN commerce_fulfillment_lines line ON line.id=a.fulfillment_line_id
 JOIN commerce_order_lines ol ON ol.id=line.order_line_id AND ol.item_type<>'service'
 JOIN commerce_fulfillments f ON f.id=line.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id AND o.id=ol.order_id AND o.kind='purchase'
 WHERE a.quality_hold_id IS NOT NULL AND a.disposition='quarantine' UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,NULL::text lot_id,line.id source_id,r.id owner_id,line.quantity_milli,line.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted') AND NOT EXISTS(SELECT 1 FROM commerce_return_lot_allocations allocation WHERE allocation.return_line_id=line.id) UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text||'-'||allocation.lot_ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,allocation.lot_id,allocation.id source_id,r.id owner_id,allocation.quantity_milli,allocation.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 JOIN (SELECT *,row_number() OVER (PARTITION BY return_line_id ORDER BY id)-1 lot_ordinal FROM commerce_return_lot_allocations) allocation ON allocation.return_line_id=line.id
 JOIN inventory_fulfillment_lot_allocations original ON original.id=allocation.fulfillment_allocation_id AND original.fulfillment_line_id=fl.id AND original.lot_id=allocation.lot_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin WHERE kind=? AND hold_id=? AND company_id=? AND branch_id=? AND warehouse_id=? AND product_id=? AND lot_id IS NOT DISTINCT FROM ?::text AND quantity_milli=? AND (kind='receipt' OR (source_id=? AND created_by=?))"#;
const READ_QUALITY_ORIGIN_ROW: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_QUALITY_ORIGIN_ROW,
    sql: SQL_QUALITY_ORIGIN_ROW,
    bind_count: 10,
};

/// Native authority for the quality origin-rows fragment
/// (retire.commerce.next-read-family-27): byte-exact successor of the retired
/// TypeScript `commerceQualityOriginRows` union. This is the same body
/// `SQL_QUALITY_ORIGIN_ROW` wraps as its origin subquery; Quality correlated
/// history scopes embed this exact text, so it stays on the validated
/// zero-bind fragment channel; no standalone binds.
pub const RD_QUALITY_ORIGIN_ROWS: &str = "commerce_rd_quality_origin_rows";
const SQL_QUALITY_ORIGIN_ROWS: &str = r#"SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
 FROM inventory_fulfillment_lot_allocations a JOIN commerce_fulfillment_lines line ON line.id=a.fulfillment_line_id
 JOIN commerce_order_lines ol ON ol.id=line.order_line_id AND ol.item_type<>'service'
 JOIN commerce_fulfillments f ON f.id=line.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id AND o.id=ol.order_id AND o.kind='purchase'
 WHERE a.quality_hold_id IS NOT NULL AND a.disposition='quarantine' UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,NULL::text lot_id,line.id source_id,r.id owner_id,line.quantity_milli,line.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted') AND NOT EXISTS(SELECT 1 FROM commerce_return_lot_allocations allocation WHERE allocation.return_line_id=line.id) UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text||'-'||allocation.lot_ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,allocation.lot_id,allocation.id source_id,r.id owner_id,allocation.quantity_milli,allocation.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 JOIN (SELECT *,row_number() OVER (PARTITION BY return_line_id ORDER BY id)-1 lot_ordinal FROM commerce_return_lot_allocations) allocation ON allocation.return_line_id=line.id
 JOIN inventory_fulfillment_lot_allocations original ON original.id=allocation.fulfillment_allocation_id AND original.fulfillment_line_id=fl.id AND original.lot_id=allocation.lot_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')"#;
const READ_QUALITY_ORIGIN_ROWS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_QUALITY_ORIGIN_ROWS,
    sql: SQL_QUALITY_ORIGIN_ROWS,
    bind_count: 0,
};

/// Retained landed-cost receipt-source body byte-exact (formerly the
/// TypeScript `commerceLandedCostReceiptSources` template); shared by the
/// standalone receipt read below and the zero-bind fragment channel.
const SQL_LANDED_COST_RECEIPT_SOURCES: &str = r#"SELECT f.id,o.id order_id,o.company_id,o.branch_id,o.warehouse_id,f.journal_id,w.status='active' warehouse_active,
 jsonb_build_object('receipt',jsonb_build_array(f.id,f.order_id,f.fulfillment_date,f.journal_id,f.created_at),'order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.kind,o.currency),'lines',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',fl.id,'orderLine',fl.order_line_id,'product',ol.product_id,'kind',ol.item_type,'quantity',fl.quantity_milli,'value',fl.value_minor,'lots',COALESCE((SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM inventory_fulfillment_lot_allocations a WHERE a.fulfillment_line_id=fl.id),'[]'::jsonb)) ORDER BY fl.id) FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id WHERE fl.fulfillment_id=f.id),'[]'::jsonb)) witness
 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id AND o.kind='purchase' JOIN commerce_warehouses w ON w.id=o.warehouse_id AND w.company_id=o.company_id AND w.branch_id=o.branch_id
 WHERE EXISTS(SELECT 1 FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.item_type<>'service' WHERE fl.fulfillment_id=f.id)"#;

/// Native authority for the landed-cost receipt-source fragment. Inventory
/// composite witnesses embed this exact text; it carries no binds of its own.
pub const RD_LANDED_COST_RECEIPT_SOURCES: &str = "commerce_rd_landed_cost_receipt_sources";
const READ_LANDED_COST_RECEIPT_SOURCES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_LANDED_COST_RECEIPT_SOURCES,
    sql: SQL_LANDED_COST_RECEIPT_SOURCES,
    bind_count: 0,
};

/// Owner source-scope fragments (retire.commerce.next-read-family-24):
/// byte-exact successors of the retired TypeScript `commerceSourceReadScope`
/// builders in `record-purchases.ts`. The allowed arm embeds the clocked
/// purchase EXISTS (the three closed history capability predicates for
/// `sales.quotes`/`sales.orders`/`supply.purchasing` over
/// `commerce_source_clock.now_ms`, generated by the commercial catalogue
/// renderer) and the identity assignment guard; its seven `?` binds are
/// supplied by the TypeScript caller on its own unit. The read-denied arm
/// is the bare `NOT (relevant)` form with no binds.
pub const RD_SOURCE_SCOPE_STAFF: &str = "commerce_rd_source_scope_staff";
const SQL_SOURCE_SCOPE_STAFF: &str = r#"(NOT (staff_notifications.record_type='commerce_order') OR EXISTS(WITH commerce_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM commerce_orders o CROSS JOIN commerce_source_clock WHERE o.id=staff_notifications.record_id AND o.company_id=staff_notifications.company_id AND ((o.kind='quote' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=commerce_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=commerce_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) OR (o.kind='sales' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=commerce_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=commerce_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) OR (o.kind='purchase' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=commerce_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=commerce_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=o.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id))))"#;
const READ_SOURCE_SCOPE_STAFF: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SOURCE_SCOPE_STAFF,
    sql: SQL_SOURCE_SCOPE_STAFF,
    bind_count: 0,
};

pub const RD_SOURCE_SCOPE_STAFF_READ_DENIED: &str = "commerce_rd_source_scope_staff_read_denied";
const SQL_SOURCE_SCOPE_STAFF_READ_DENIED: &str =
    r#"NOT (staff_notifications.record_type='commerce_order')"#;
const READ_SOURCE_SCOPE_STAFF_READ_DENIED: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SOURCE_SCOPE_STAFF_READ_DENIED,
        sql: SQL_SOURCE_SCOPE_STAFF_READ_DENIED,
        bind_count: 0,
    };

pub const RD_SOURCE_SCOPE_INBOX: &str = "commerce_rd_source_scope_inbox";
const SQL_SOURCE_SCOPE_INBOX: &str = r#"(NOT (e.source_type='commerce_order') OR EXISTS(WITH commerce_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM commerce_orders o CROSS JOIN commerce_source_clock WHERE o.id=e.source_id AND o.company_id=e.company_id AND ((o.kind='quote' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=commerce_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=commerce_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) OR (o.kind='sales' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=commerce_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=commerce_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) OR (o.kind='purchase' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=commerce_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=commerce_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=o.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id))))"#;
const READ_SOURCE_SCOPE_INBOX: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SOURCE_SCOPE_INBOX,
    sql: SQL_SOURCE_SCOPE_INBOX,
    bind_count: 0,
};

pub const RD_SOURCE_SCOPE_INBOX_READ_DENIED: &str = "commerce_rd_source_scope_inbox_read_denied";
const SQL_SOURCE_SCOPE_INBOX_READ_DENIED: &str = r#"NOT (e.source_type='commerce_order')"#;
const READ_SOURCE_SCOPE_INBOX_READ_DENIED: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SOURCE_SCOPE_INBOX_READ_DENIED,
        sql: SQL_SOURCE_SCOPE_INBOX_READ_DENIED,
        bind_count: 0,
    };

pub const RD_SOURCE_SCOPE_RECORDS: &str = "commerce_rd_source_scope_records";
const SQL_SOURCE_SCOPE_RECORDS: &str = r#"(NOT ((module_id IN ('sales','procurement') AND EXISTS(SELECT 1 FROM commerce_orders o WHERE o.id=workspace_records.id))) OR EXISTS(WITH commerce_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM commerce_orders o CROSS JOIN commerce_source_clock WHERE o.id=workspace_records.id AND o.company_id=workspace_records.company_id AND ((o.kind='quote' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=commerce_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=commerce_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) OR (o.kind='sales' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=commerce_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=commerce_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) OR (o.kind='purchase' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=commerce_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=commerce_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=o.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id))))"#;
const READ_SOURCE_SCOPE_RECORDS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SOURCE_SCOPE_RECORDS,
    sql: SQL_SOURCE_SCOPE_RECORDS,
    bind_count: 0,
};

pub const RD_SOURCE_SCOPE_RECORDS_READ_DENIED: &str =
    "commerce_rd_source_scope_records_read_denied";
const SQL_SOURCE_SCOPE_RECORDS_READ_DENIED: &str = r#"NOT ((module_id IN ('sales','procurement') AND EXISTS(SELECT 1 FROM commerce_orders o WHERE o.id=workspace_records.id)))"#;
const READ_SOURCE_SCOPE_RECORDS_READ_DENIED: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SOURCE_SCOPE_RECORDS_READ_DENIED,
        sql: SQL_SOURCE_SCOPE_RECORDS_READ_DENIED,
        bind_count: 0,
    };

/// Posting-proof fragments (retire.commerce.next-read-family-25):
/// byte-exact successors of the retired TypeScript literals in
/// `manufacturing-existing-posting-proof.ts`,
/// `service-parts-posting-proof.ts` and the head composed in
/// `sales-goods-posting-sources.ts` over the
/// `commerce_rd_dedupe_sales_fulfillment_from` tail. No binds.
pub const RD_MANUFACTURING_POSTING_RECEIPT_ROWS: &str =
    "commerce_rd_manufacturing_posting_receipt_rows";
const SQL_MANUFACTURING_POSTING_RECEIPT_ROWS: &str = r#"SELECT r.* FROM command_receipts r WHERE
 (r.operation='commerce.manufacturing-posting-setup.initialize' AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='configured' AND r.result_json::jsonb->>'version'='1' AND r.authority_json::jsonb->>'companyId'=r.record_id)
 OR (r.operation='commerce.manufacturing-posting-setup.confirm-existing' AND jsonb_exists(r.result_json::jsonb,'_manufacturingExistingPostingSetup')
 AND r.authority_json::jsonb->>'companyId'=r.record_id AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='confirmed-existing' AND r.result_json::jsonb->>'version'='1'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'kind'='manufacturing-existing-posting-setup'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'companyId'=r.record_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'confirmationCommandId'=r.command_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'company_id'=r.record_id)"#;
const READ_MANUFACTURING_POSTING_RECEIPT_ROWS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_MANUFACTURING_POSTING_RECEIPT_ROWS,
        sql: SQL_MANUFACTURING_POSTING_RECEIPT_ROWS,
        bind_count: 0,
    };

pub const RD_SERVICE_PARTS_POSTING_SOURCE_ROWS: &str =
    "commerce_rd_service_parts_posting_source_rows";
const SQL_SERVICE_PARTS_POSTING_SOURCE_ROWS: &str = r#"SELECT receipt.command_id,receipt.record_id company_id,receipt.request_hash,receipt.result_json::jsonb->'_servicePartsPostingSetup' source_proof,receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping' mapping
 FROM command_receipts receipt WHERE to_regclass('commerce_service_parts_posting_sources') IS NOT NULL
 AND receipt.operation IN ('commerce.service-parts-posting-setup.initialize','commerce.service-parts-posting-setup.confirm-existing')
 AND receipt.authority_json::jsonb->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->>'id'=receipt.record_id AND receipt.result_json::jsonb->>'version'='1'
 AND receipt.result_json::jsonb->>'status'=CASE receipt.operation WHEN 'commerce.service-parts-posting-setup.initialize' THEN 'configured' ELSE 'confirmed-existing' END
 AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'kind'='service-parts-posting-setup' AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'commandId'=receipt.command_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping'->>'company_id'=receipt.record_id"#;
const READ_SERVICE_PARTS_POSTING_SOURCE_ROWS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SERVICE_PARTS_POSTING_SOURCE_ROWS,
        sql: SQL_SERVICE_PARTS_POSTING_SOURCE_ROWS,
        bind_count: 0,
    };

pub const RD_SALES_GOODS_POSTING_SOURCES: &str = "commerce_rd_sales_goods_posting_sources";
const SQL_SALES_GOODS_POSTING_SOURCES: &str = r#"SELECT f.id,f.invoice_id,o.company_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE o.kind='sales'"#;
const READ_SALES_GOODS_POSTING_SOURCES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SALES_GOODS_POSTING_SOURCES,
    sql: SQL_SALES_GOODS_POSTING_SOURCES,
    bind_count: 0,
};

/// Caller binds 4 positional values.
pub const RD_LANDED_COST_RECEIPT: &str = "commerce_rd_landed_cost_receipt";
const SQL_LANDED_COST_RECEIPT: &str = r#"SELECT id,order_id,company_id,branch_id,warehouse_id,journal_id,warehouse_active,witness::text witness FROM (SELECT f.id,o.id order_id,o.company_id,o.branch_id,o.warehouse_id,f.journal_id,w.status='active' warehouse_active,
 jsonb_build_object('receipt',jsonb_build_array(f.id,f.order_id,f.fulfillment_date,f.journal_id,f.created_at),'order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.kind,o.currency),'lines',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',fl.id,'orderLine',fl.order_line_id,'product',ol.product_id,'kind',ol.item_type,'quantity',fl.quantity_milli,'value',fl.value_minor,'lots',COALESCE((SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM inventory_fulfillment_lot_allocations a WHERE a.fulfillment_line_id=fl.id),'[]'::jsonb)) ORDER BY fl.id) FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id WHERE fl.fulfillment_id=f.id),'[]'::jsonb)) witness
 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id AND o.kind='purchase' JOIN commerce_warehouses w ON w.id=o.warehouse_id AND w.company_id=o.company_id AND w.branch_id=o.branch_id
 WHERE EXISTS(SELECT 1 FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.item_type<>'service' WHERE fl.fulfillment_id=f.id)) actual_receipt WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)"#;
const READ_LANDED_COST_RECEIPT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_LANDED_COST_RECEIPT,
    sql: SQL_LANDED_COST_RECEIPT,
    bind_count: 4,
};

/// Caller binds 1 positional values.
pub const RD_SUPPLIER_BILL_MATCH_RECEIPT_IDS: &str = "commerce_rd_supplier_bill_match_receipt_ids";
const SQL_SUPPLIER_BILL_RECEIPT_IDS: &str = r#"SELECT fulfillment_id FROM (SELECT "id","match_id","fulfillment_id","captured_version","active" FROM procurement_bill_match_receipts) procurement_bill_match_receipts WHERE match_id=?"#;
const READ_SUPPLIER_BILL_RECEIPT_IDS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SUPPLIER_BILL_MATCH_RECEIPT_IDS,
    sql: SQL_SUPPLIER_BILL_RECEIPT_IDS,
    bind_count: 1,
};

/// Caller binds 1 positional values.
pub const RD_SUPPLIER_BILL_MATCH_RECEIPT_IDS_ACTIVE: &str =
    "commerce_rd_supplier_bill_match_receipt_ids_active";
const SQL_SUPPLIER_BILL_RECEIPT_IDS_ACTIVE: &str = r#"SELECT fulfillment_id FROM (SELECT "id","match_id","fulfillment_id","captured_version","active" FROM procurement_bill_match_receipts) procurement_bill_match_receipts WHERE match_id=? AND active=TRUE"#;
const READ_SUPPLIER_BILL_RECEIPT_IDS_ACTIVE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SUPPLIER_BILL_MATCH_RECEIPT_IDS_ACTIVE,
        sql: SQL_SUPPLIER_BILL_RECEIPT_IDS_ACTIVE,
        bind_count: 1,
    };

/// Caller binds 1 positional values.
pub const RD_INITIAL_STOCK_SOURCE: &str = "commerce_rd_initial_stock_source";
const SQL_INITIAL_STOCK_SOURCE: &str = r#"SELECT s.*,r.command_id goods_setup_command_id,r.request_hash goods_setup_request_hash
  FROM commerce_settings s JOIN command_receipts r ON r.record_id=s.company_id
   AND r.operation='commerce.sales-goods-posting-setup.initialize'
   AND r.authority_json::jsonb->>'companyId'=s.company_id
   AND r.result_json::jsonb->>'id'=s.company_id AND r.result_json::jsonb->>'status'='configured'
   AND r.result_json::jsonb->>'version'='1'
  WHERE s.company_id=? ORDER BY r.created_at,r.command_id LIMIT 1"#;
const READ_INITIAL_STOCK_SOURCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_INITIAL_STOCK_SOURCE,
    sql: SQL_INITIAL_STOCK_SOURCE,
    bind_count: 1,
};

/// Caller binds 1 positional values.
pub const RD_MFG_INITIAL_STOCK_SOURCE: &str = "commerce_rd_mfg_initial_stock_source";
const SQL_MFG_INITIAL_STOCK_SOURCE: &str = r#"SELECT s.*,r.command_id manufacturing_setup_command_id,r.request_hash manufacturing_setup_request_hash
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
const READ_MFG_INITIAL_STOCK_SOURCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_MFG_INITIAL_STOCK_SOURCE,
    sql: SQL_MFG_INITIAL_STOCK_SOURCE,
    bind_count: 1,
};

/// Caller binds 1 positional values.
pub const RD_SERVICE_INITIAL_STOCK_SOURCE: &str = "commerce_rd_service_initial_stock_source";
const SQL_SERVICE_INITIAL_STOCK_SOURCE: &str = r#"SELECT s.*,source.command_id service_setup_command_id,source.request_hash service_setup_request_hash
 FROM commerce_settings s JOIN (SELECT receipt.command_id,receipt.record_id company_id,receipt.request_hash,receipt.result_json::jsonb->'_servicePartsPostingSetup' source_proof,receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping' mapping
 FROM command_receipts receipt WHERE to_regclass('commerce_service_parts_posting_sources') IS NOT NULL
 AND receipt.operation IN ('commerce.service-parts-posting-setup.initialize','commerce.service-parts-posting-setup.confirm-existing')
 AND receipt.authority_json::jsonb->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->>'id'=receipt.record_id AND receipt.result_json::jsonb->>'version'='1'
 AND receipt.result_json::jsonb->>'status'=CASE receipt.operation WHEN 'commerce.service-parts-posting-setup.initialize' THEN 'configured' ELSE 'confirmed-existing' END
 AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'kind'='service-parts-posting-setup' AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'commandId'=receipt.command_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping'->>'company_id'=receipt.record_id) source ON source.company_id=s.company_id AND source.mapping=to_jsonb(s)
 JOIN finance_charts chart ON chart.id=s.chart_id AND chart.company_id=s.company_id AND chart.base_currency=s.currency AND chart.status='active'
 WHERE s.company_id=? ORDER BY source.command_id LIMIT 1"#;
const READ_SERVICE_INITIAL_STOCK_SOURCE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SERVICE_INITIAL_STOCK_SOURCE,
        sql: SQL_SERVICE_INITIAL_STOCK_SOURCE,
        bind_count: 1,
    };

/// Caller binds 3 positional values.
pub const RD_POS_INITIAL_STOCK_SOURCE: &str = "commerce_rd_pos_initial_stock_source";
const SQL_POS_INITIAL_STOCK_SOURCE: &str = r#"SELECT settings.*,mapping.command_id pos_setup_command_id,mapping.request_hash pos_setup_request_hash,accounting.bootstrap_receipt_id,accounting.bootstrap_request_hash,accounting.bootstrap_audit_id,accounting.approval_receipt_id,accounting.approval_request_hash,accounting.approval_audit_id,accounting.accounting_image_hash,accounting.accounting_image,accounting.company_id IS NOT NULL accounting_approved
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
const READ_POS_INITIAL_STOCK_SOURCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POS_INITIAL_STOCK_SOURCE,
    sql: SQL_POS_INITIAL_STOCK_SOURCE,
    bind_count: 3,
};

/// Caller binds 3 positional values.
pub const RD_GUARD_ORDER_STATE: &str = "commerce_rd_guard_order_state";
const SQL_GUARD_ORDER_STATE: &str =
    r#"EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND version=? AND state IN (?))"#;
const READ_GUARD_ORDER_STATE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_ORDER_STATE,
    sql: SQL_GUARD_ORDER_STATE,
    bind_count: 3,
};

/// Caller binds 4 positional values.
pub const RD_GUARD_ORDER_STATES: &str = "commerce_rd_guard_order_states";
const SQL_GUARD_ORDER_STATES: &str =
    r#"EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND version=? AND state IN (?,?))"#;
const READ_GUARD_ORDER_STATES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_ORDER_STATES,
    sql: SQL_GUARD_ORDER_STATES,
    bind_count: 4,
};

/// Caller binds 5 positional values.
pub const RD_PURCHASE_REQUEST_ORDER_ROWS: &str = "commerce_rd_purchase_request_order_rows";
const SQL_PURCHASE_REQUEST_ORDER_ROWS: &str = r#"SELECT o.id,o.state,o.version FROM commerce_orders o WHERE o.company_id=? AND o.kind='purchase' AND o.branch_id IS NOT DISTINCT FROM ? AND o.department_id IS NOT DISTINCT FROM ? AND (o.id=? OR EXISTS(SELECT 1 FROM (SELECT "request_id","order_id","rfq_id","request_version","request_evidence_version","linked_by","created_at" FROM procurement_request_orders) l WHERE l.request_id=? AND l.order_id=o.id)) ORDER BY o.id"#;
const READ_PURCHASE_REQUEST_ORDER_ROWS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PURCHASE_REQUEST_ORDER_ROWS,
    sql: SQL_PURCHASE_REQUEST_ORDER_ROWS,
    bind_count: 5,
};

/// Caller binds 6 positional values.
pub const RD_GUARD_PURCHASE_ORDER_VERSION: &str = "commerce_rd_guard_purchase_order_version";
const SQL_GUARD_PURCHASE_ORDER_VERSION: &str = r#"EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=? AND state=? AND kind='purchase' AND branch_id IS NOT DISTINCT FROM ? AND department_id IS NOT DISTINCT FROM ?)"#;
const READ_GUARD_PURCHASE_ORDER_VERSION: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_PURCHASE_ORDER_VERSION,
        sql: SQL_GUARD_PURCHASE_ORDER_VERSION,
        bind_count: 6,
    };

/// Caller binds 1 positional values.
pub const RD_GUARD_RETURN_INVOICE_UNREJECTED: &str = "commerce_rd_guard_return_invoice_unrejected";
const SQL_GUARD_RETURN_INVOICE_UNREJECTED: &str =
    r#"NOT EXISTS(SELECT 1 FROM commerce_returns WHERE invoice_id=? AND status!='rejected')"#;
const READ_GUARD_RETURN_INVOICE_UNREJECTED: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_RETURN_INVOICE_UNREJECTED,
        sql: SQL_GUARD_RETURN_INVOICE_UNREJECTED,
        bind_count: 1,
    };

/// Caller binds 2 positional values.
pub const RD_GUARD_RETURN_PENDING_APPROVED: &str = "commerce_rd_guard_return_pending_approved";
const SQL_GUARD_RETURN_PENDING_APPROVED: &str = r#"NOT EXISTS(SELECT 1 FROM commerce_returns WHERE company_id=? AND status='approved' AND return_date<=?)"#;
const READ_GUARD_RETURN_PENDING_APPROVED: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_RETURN_PENDING_APPROVED,
        sql: SQL_GUARD_RETURN_PENDING_APPROVED,
        bind_count: 2,
    };

/// Caller binds 2 positional values.
pub const RD_RETURN_CREDIT_ACCOUNT_TOTALS: &str = "commerce_rd_return_credit_account_totals";
const SQL_RETURN_CREDIT_ACCOUNT_TOTALS: &str = r#"SELECT l.account_id,SUM(l.credit_minor-l.debit_minor)::bigint transaction_amount,
   SUM(l.base_credit_minor-l.base_debit_minor)::bigint base_amount FROM commerce_returns r JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.journal_id=r.credit_journal_id
   WHERE r.invoice_id=? AND r.id<>? AND r.status IN ('approved','posted') GROUP BY l.account_id"#;
const READ_RETURN_CREDIT_ACCOUNT_TOTALS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_RETURN_CREDIT_ACCOUNT_TOTALS,
        sql: SQL_RETURN_CREDIT_ACCOUNT_TOTALS,
        bind_count: 2,
    };

/// Caller binds 1 positional values.
pub const RD_BILLING_TEST_ENTRY: &str = "commerce_rd_billing_test_entry";
const SQL_BILLING_TEST_ENTRY: &str = r#"SELECT entry_kind,amount_satang FROM billing_test_finance_entries
        WHERE source_key=?"#;
const READ_BILLING_TEST_ENTRY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_BILLING_TEST_ENTRY,
    sql: SQL_BILLING_TEST_ENTRY,
    bind_count: 1,
};

/// Caller binds 1 positional values.
pub const RD_BILLING_TEST_SOURCE_KEY: &str = "commerce_rd_billing_test_source_key";
const SQL_BILLING_TEST_SOURCE_KEY: &str =
    r#"SELECT 1 FROM billing_test_finance_entries WHERE source_key=?"#;
const READ_BILLING_TEST_SOURCE_KEY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_BILLING_TEST_SOURCE_KEY,
    sql: SQL_BILLING_TEST_SOURCE_KEY,
    bind_count: 1,
};

/// Caller binds 1 positional values.
pub const RD_BILLING_TEST_TOTALS: &str = "commerce_rd_billing_test_totals";
const SQL_BILLING_TEST_TOTALS: &str = r#"SELECT
      COALESCE(SUM(CASE WHEN entry_kind='issued' THEN amount_satang ELSE 0 END),0)::bigint issued,
      COALESCE(SUM(CASE WHEN entry_kind='receipt' THEN amount_satang ELSE 0 END),0)::bigint received,
      COALESCE(SUM(CASE WHEN entry_kind='void' THEN amount_satang ELSE 0 END),0)::bigint reversed,
      COALESCE(SUM(CASE WHEN entry_kind='credit' THEN amount_satang WHEN entry_kind='credit_reversal' THEN -amount_satang ELSE 0 END),0)::bigint credited
      FROM billing_test_finance_entries WHERE stripe_invoice_id=?"#;
const READ_BILLING_TEST_TOTALS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_BILLING_TEST_TOTALS,
    sql: SQL_BILLING_TEST_TOTALS,
    bind_count: 1,
};

/// Caller binds 1 positional values.
pub const RD_BILLING_TEST_BALANCE: &str = "commerce_rd_billing_test_balance";
const SQL_BILLING_TEST_BALANCE: &str = r#"SELECT COALESCE(SUM(l.debit_satang-l.credit_satang),0)::bigint balance
      FROM billing_test_finance_lines l JOIN billing_test_finance_entries e ON e.source_key=l.source_key
      WHERE e.stripe_invoice_id=? AND l.account_code='accounts_receivable'"#;
const READ_BILLING_TEST_BALANCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_BILLING_TEST_BALANCE,
    sql: SQL_BILLING_TEST_BALANCE,
    bind_count: 1,
};

/// Caller binds 2 positional values.
pub const RD_POLICY_COMMERCE_ORDER: &str = "commerce_rd_policy_commerce_order";
const SQL_POLICY_COMMERCE_ORDER: &str = r#"SELECT company_id,branch_id AS branch_id,NULL AS department_id,version AS version FROM commerce_orders WHERE id=? AND company_id=?"#;
const READ_POLICY_COMMERCE_ORDER: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POLICY_COMMERCE_ORDER,
    sql: SQL_POLICY_COMMERCE_ORDER,
    bind_count: 2,
};

/// Caller binds 2 positional values.
pub const RD_POLICY_COMMERCE_ORDER_DELIVERY: &str = "commerce_rd_policy_commerce_order_delivery";
const SQL_POLICY_COMMERCE_ORDER_DELIVERY: &str = r#"SELECT company_id,branch_id AS branch_id,department_id AS department_id,version AS version FROM commerce_orders WHERE id=? AND company_id=? AND kind='sales'"#;
const READ_POLICY_COMMERCE_ORDER_DELIVERY: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_POLICY_COMMERCE_ORDER_DELIVERY,
        sql: SQL_POLICY_COMMERCE_ORDER_DELIVERY,
        bind_count: 2,
    };

/// Caller binds 2 positional values.
pub const RD_POLICY_COMMERCE_RETURN: &str = "commerce_rd_policy_commerce_return";
const SQL_POLICY_COMMERCE_RETURN: &str = r#"SELECT company_id,branch_id AS branch_id,NULL AS department_id,version AS version FROM commerce_returns WHERE id=? AND company_id=?"#;
const READ_POLICY_COMMERCE_RETURN: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POLICY_COMMERCE_RETURN,
    sql: SQL_POLICY_COMMERCE_RETURN,
    bind_count: 2,
};

/// Caller binds 2 positional values.
pub const RD_POLICY_PURCHASE_ORDER_DESCRIPTOR: &str =
    "commerce_rd_policy_purchase_order_descriptor";
const SQL_POLICY_PURCHASE_ORDER_DESCRIPTOR: &str = r#"SELECT company_id,branch_id AS branch_id,NULL AS department_id,version AS version FROM commerce_orders WHERE id=? AND company_id=? AND kind='purchase'"#;
const READ_POLICY_PURCHASE_ORDER_DESCRIPTOR: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_POLICY_PURCHASE_ORDER_DESCRIPTOR,
        sql: SQL_POLICY_PURCHASE_ORDER_DESCRIPTOR,
        bind_count: 2,
    };

/// Caller binds 2 positional values.
pub const RD_ATTACHMENT_WITNESS_ORDER: &str = "commerce_rd_attachment_witness_order";
const SQL_ATTACHMENT_WITNESS_ORDER: &str = r#"SELECT (SELECT to_jsonb(commerce_file_target)-'version'-'updated_at' FROM commerce_orders commerce_file_target WHERE commerce_file_target.id=? AND commerce_file_target.company_id=?)::text witness"#;
const READ_ATTACHMENT_WITNESS_ORDER: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_ATTACHMENT_WITNESS_ORDER,
    sql: SQL_ATTACHMENT_WITNESS_ORDER,
    bind_count: 2,
};

/// Caller binds 2 positional values.
pub const RD_ATTACHMENT_WITNESS_FULFILLMENT: &str = "commerce_rd_attachment_witness_fulfillment";
const SQL_ATTACHMENT_WITNESS_FULFILLMENT: &str = r#"SELECT (SELECT to_jsonb(commerce_file_target)-'version'-'updated_at' FROM commerce_fulfillments commerce_file_target WHERE commerce_file_target.id=? AND EXISTS(SELECT 1 FROM commerce_orders parent WHERE parent.id=commerce_file_target.order_id AND parent.company_id=?))::text witness"#;
const READ_ATTACHMENT_WITNESS_FULFILLMENT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ATTACHMENT_WITNESS_FULFILLMENT,
        sql: SQL_ATTACHMENT_WITNESS_FULFILLMENT,
        bind_count: 2,
    };

/// Caller binds 2 positional values.
pub const RD_ATTACHMENT_WITNESS_RETURN: &str = "commerce_rd_attachment_witness_return";
const SQL_ATTACHMENT_WITNESS_RETURN: &str = r#"SELECT (SELECT to_jsonb(commerce_file_target)-'version'-'updated_at' FROM commerce_returns commerce_file_target WHERE commerce_file_target.id=? AND commerce_file_target.company_id=?)::text witness"#;
const READ_ATTACHMENT_WITNESS_RETURN: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_ATTACHMENT_WITNESS_RETURN,
    sql: SQL_ATTACHMENT_WITNESS_RETURN,
    bind_count: 2,
};

/// Caller binds 7 positional values.
pub const RD_GUARD_ATTACHMENT_SOURCE_ORDER: &str = "commerce_rd_guard_attachment_source_order";
const SQL_GUARD_ATTACHMENT_SOURCE_ORDER: &str = r#"(SELECT to_jsonb(commerce_file_target)-'version'-'updated_at' FROM commerce_orders commerce_file_target WHERE commerce_file_target.id=?)=?::jsonb AND EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?::text AND department_id IS NOT DISTINCT FROM ?::text)"#;
const READ_GUARD_ATTACHMENT_SOURCE_ORDER: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ATTACHMENT_SOURCE_ORDER,
        sql: SQL_GUARD_ATTACHMENT_SOURCE_ORDER,
        bind_count: 7,
    };

/// Caller binds 7 positional values.
pub const RD_GUARD_ATTACHMENT_SOURCE_FULFILLMENT: &str =
    "commerce_rd_guard_attachment_source_fulfillment";
const SQL_GUARD_ATTACHMENT_SOURCE_FULFILLMENT: &str = r#"(SELECT to_jsonb(commerce_file_target)-'version'-'updated_at' FROM commerce_fulfillments commerce_file_target WHERE commerce_file_target.id=?)=?::jsonb AND EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?::text AND department_id IS NOT DISTINCT FROM ?::text)"#;
const READ_GUARD_ATTACHMENT_SOURCE_FULFILLMENT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ATTACHMENT_SOURCE_FULFILLMENT,
        sql: SQL_GUARD_ATTACHMENT_SOURCE_FULFILLMENT,
        bind_count: 7,
    };

/// Caller binds 7 positional values.
pub const RD_GUARD_ATTACHMENT_SOURCE_RETURN: &str = "commerce_rd_guard_attachment_source_return";
const SQL_GUARD_ATTACHMENT_SOURCE_RETURN: &str = r#"(SELECT to_jsonb(commerce_file_target)-'version'-'updated_at' FROM commerce_returns commerce_file_target WHERE commerce_file_target.id=?)=?::jsonb AND EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?::text AND department_id IS NOT DISTINCT FROM ?::text)"#;
const READ_GUARD_ATTACHMENT_SOURCE_RETURN: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ATTACHMENT_SOURCE_RETURN,
        sql: SQL_GUARD_ATTACHMENT_SOURCE_RETURN,
        bind_count: 7,
    };

/// Caller binds 2 positional values.
pub const RD_STOCK_AVAILABLE_ROWS: &str = "commerce_rd_stock_available_rows";
const SQL_STOCK_AVAILABLE_ROWS: &str = r#"SELECT w.id warehouse_id,w.name warehouse_name,p.id product_id,p.sku,p.name product_name,p.unit,p.tracking_mode,
  GREATEST(0,s.quantity_milli-COALESCE((SELECT SUM(r.quantity_milli)::bigint FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0)
  -inventory_quarantined_quantity(s.warehouse_id,s.product_id)) available_milli
  FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN commerce_warehouses w ON w.id=s.warehouse_id JOIN commerce_products p ON p.id=s.product_id
  WHERE w.company_id=? AND p.company_id=w.company_id AND w.branch_id=? AND w.status='active' AND p.status='active' AND s.quantity_milli>0
  ORDER BY w.name,p.sku LIMIT 200"#;
const READ_STOCK_AVAILABLE_ROWS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_STOCK_AVAILABLE_ROWS,
    sql: SQL_STOCK_AVAILABLE_ROWS,
    bind_count: 2,
};

/// Caller binds 4 positional values.
pub const RD_STOCK_SERVICE_ROW: &str = "commerce_rd_stock_service_row";
const SQL_STOCK_SERVICE_ROW: &str = r#"SELECT s.*,p.tracking_mode,w.branch_id
  FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN commerce_products p ON p.id=s.product_id AND p.company_id=? JOIN commerce_warehouses w ON w.id=s.warehouse_id AND w.company_id=p.company_id
  WHERE s.warehouse_id=? AND s.product_id=? AND w.branch_id=? AND p.status='active' AND w.status='active'"#;
const READ_STOCK_SERVICE_ROW: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_STOCK_SERVICE_ROW,
    sql: SQL_STOCK_SERVICE_ROW,
    bind_count: 4,
};

/// Caller binds 4 positional values.
pub const RD_GUARD_STOCK_AVAILABLE: &str = "commerce_rd_guard_stock_available";
const SQL_GUARD_STOCK_AVAILABLE: &str = r#"EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s WHERE s.warehouse_id=? AND s.product_id=? AND s.quantity_milli-
    COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0)
    -inventory_quarantined_quantity(s.warehouse_id,s.product_id)+?>=?)"#;
const READ_GUARD_STOCK_AVAILABLE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_GUARD_STOCK_AVAILABLE,
    sql: SQL_GUARD_STOCK_AVAILABLE,
    bind_count: 4,
};

/// Caller binds 3 positional values.
pub const RD_COUNT_STOCK_OPTIONS: &str = "commerce_rd_count_stock_options";
const SQL_COUNT_STOCK_OPTIONS: &str = r#"SELECT s.* FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?)"#;
const READ_COUNT_STOCK_OPTIONS: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_COUNT_STOCK_OPTIONS,
    sql: SQL_COUNT_STOCK_OPTIONS,
    bind_count: 3,
};

/// Caller binds 3 positional values.
pub const RD_TRANSFER_STOCK_AVAILABLE: &str = "commerce_rd_transfer_stock_available";
const SQL_TRANSFER_STOCK_AVAILABLE: &str = r#"SELECT s.*,GREATEST(0,s.quantity_milli-GREATEST(inventory_quarantined_quantity(s.warehouse_id,s.product_id),COALESCE((SELECT SUM(r.quantity_milli)::bigint FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0))) available_milli,p.sku,p.name,p.unit,p.tracking_mode FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN commerce_products p ON p.id=s.product_id JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=? AND w.status='active' AND p.status='active' AND s.quantity_milli>0 AND (?::text IS NULL OR w.branch_id=?) ORDER BY p.sku"#;
const READ_TRANSFER_STOCK_AVAILABLE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_TRANSFER_STOCK_AVAILABLE,
    sql: SQL_TRANSFER_STOCK_AVAILABLE,
    bind_count: 3,
};

/// Caller binds 3 positional values.
pub const RD_TRANSFER_STOCK_SOURCE: &str = "commerce_rd_transfer_stock_source";
const SQL_TRANSFER_STOCK_SOURCE: &str = r#"SELECT s.*,COALESCE((SELECT SUM(r.quantity_milli)::bigint FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0) reserved_milli,inventory_quarantined_quantity(s.warehouse_id,s.product_id) quarantined_milli,p.version product_version,p.name,p.unit,p.tracking_mode FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN commerce_products p ON p.id=s.product_id WHERE s.warehouse_id=? AND s.product_id=? AND p.company_id=? AND p.status='active'"#;
const READ_TRANSFER_STOCK_SOURCE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_TRANSFER_STOCK_SOURCE,
    sql: SQL_TRANSFER_STOCK_SOURCE,
    bind_count: 3,
};

/// Caller binds 5 positional values.
pub const RD_GUARD_TRANSFER_STOCK_SNAPSHOT: &str = "commerce_rd_guard_transfer_stock_snapshot";
const SQL_GUARD_TRANSFER_STOCK_SNAPSHOT: &str = r#"EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? AND quantity_milli=? AND value_minor=? AND version=?)"#;
const READ_GUARD_TRANSFER_STOCK_SNAPSHOT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_TRANSFER_STOCK_SNAPSHOT,
        sql: SQL_GUARD_TRANSFER_STOCK_SNAPSHOT,
        bind_count: 5,
    };

/// Caller binds 2 positional values.
pub const RD_PRODUCTION_STOCK_AVAILABLE: &str = "commerce_rd_production_stock_available";
const SQL_PRODUCTION_STOCK_AVAILABLE: &str = r#"SELECT s.version, GREATEST(0,quantity_milli-inventory_quarantined_quantity(s.warehouse_id,s.product_id)
        -COALESCE((SELECT SUM(r.quantity_milli)::bigint FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0)) available
        FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s WHERE warehouse_id=? AND product_id=?"#;
const READ_PRODUCTION_STOCK_AVAILABLE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PRODUCTION_STOCK_AVAILABLE,
    sql: SQL_PRODUCTION_STOCK_AVAILABLE,
    bind_count: 2,
};

/// Native successor of the purchase-boundary read `commerce_rd_purchase_source_order`.
pub const RD_PURCHASE_SOURCE_ORDER: &str = "commerce_rd_purchase_source_order";
const SQL_READ_PURCHASE_SOURCE_ORDER: &str = r#"SELECT DISTINCT o.id,o.company_id,o.branch_id,o.department_id,o.kind FROM commerce_orders o  WHERE o.id=?"#;
const READ_PURCHASE_SOURCE_ORDER: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PURCHASE_SOURCE_ORDER,
    sql: SQL_READ_PURCHASE_SOURCE_ORDER,
    bind_count: 1,
};

/// Native successor of the purchase-boundary read `commerce_rd_purchase_source_fulfillment`.
pub const RD_PURCHASE_SOURCE_FULFILLMENT: &str = "commerce_rd_purchase_source_fulfillment";
const SQL_READ_PURCHASE_SOURCE_FULFILLMENT: &str = r#"SELECT DISTINCT o.id,o.company_id,o.branch_id,o.department_id,o.kind FROM commerce_orders o JOIN commerce_fulfillments purchase_source ON purchase_source.order_id=o.id WHERE purchase_source.id=?"#;
const READ_PURCHASE_SOURCE_FULFILLMENT: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PURCHASE_SOURCE_FULFILLMENT,
    sql: SQL_READ_PURCHASE_SOURCE_FULFILLMENT,
    bind_count: 1,
};

/// Native successor of the purchase-boundary read `commerce_rd_purchase_source_return`.
pub const RD_PURCHASE_SOURCE_RETURN: &str = "commerce_rd_purchase_source_return";
const SQL_READ_PURCHASE_SOURCE_RETURN: &str = r#"SELECT DISTINCT o.id,o.company_id,o.branch_id,o.department_id,o.kind FROM commerce_orders o JOIN commerce_returns purchase_source ON purchase_source.order_id=o.id WHERE purchase_source.id=?"#;
const READ_PURCHASE_SOURCE_RETURN: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PURCHASE_SOURCE_RETURN,
    sql: SQL_READ_PURCHASE_SOURCE_RETURN,
    bind_count: 1,
};

/// Native successor of the purchase-boundary read `commerce_rd_purchase_source_invoice`.
pub const RD_PURCHASE_SOURCE_INVOICE: &str = "commerce_rd_purchase_source_invoice";
const SQL_READ_PURCHASE_SOURCE_INVOICE: &str = r#"SELECT DISTINCT o.id,o.company_id,o.branch_id,o.department_id,o.kind FROM commerce_orders o JOIN commerce_fulfillments purchase_source ON purchase_source.order_id=o.id WHERE purchase_source.invoice_id=?"#;
const READ_PURCHASE_SOURCE_INVOICE: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PURCHASE_SOURCE_INVOICE,
    sql: SQL_READ_PURCHASE_SOURCE_INVOICE,
    bind_count: 1,
};

/// Native successor of the purchase-boundary read `commerce_rd_purchase_scope_allowed`.
pub const RD_PURCHASE_SCOPE_ALLOWED: &str = "commerce_rd_purchase_scope_allowed";
const SQL_READ_PURCHASE_SCOPE_ALLOWED: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,?)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=commerce_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=commerce_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_scope"#;
const READ_PURCHASE_SCOPE_ALLOWED: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PURCHASE_SCOPE_ALLOWED,
    sql: SQL_READ_PURCHASE_SCOPE_ALLOWED,
    bind_count: 7,
};

/// Native successor of the purchase-boundary read `commerce_rd_purchase_stock_lines`.
pub const RD_PURCHASE_STOCK_LINES: &str = "commerce_rd_purchase_stock_lines";
const SQL_READ_PURCHASE_STOCK_LINES: &str = r#"SELECT 1 FROM commerce_order_lines WHERE order_id=? AND item_type!='service' AND id = ANY(string_to_array(?::text,',')) LIMIT 1"#;
const READ_PURCHASE_STOCK_LINES: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_PURCHASE_STOCK_LINES,
    sql: SQL_READ_PURCHASE_STOCK_LINES,
    bind_count: 2,
};
/// Native successors of the commerce ten one-site audit batch
/// (run-20261209-g5-lead-r2). Census
/// `.scratch/dev/render/commerce-ten-census-r2.ts` (real helpers,
/// `--conditions=react-server`, dev + prod renders): service-parts
/// entry and posting-setup entry each collapse to one fixed shape
/// when every scheduledFeaturePredicate renders TRUE (non-prod); prod
/// FALSE/EXISTS rollout and engineering-attestation shapes stay on
/// the retained TypeScript fallback behind exact TRUE gates in the
/// callers. Sales-goods documentState, record-purchases work access
/// (lead-approved ANY rewrite of the variable IN list; the caller
/// ternary `ids.length ? ... : []` is the empty guard), attachment
/// current-scope (authority x hrAppointmentVersion), attachment
/// source images (5 target shapes) and attachment-purchase guard
/// (4 permission lists) are fixed in every environment. Executive
/// metrics register the sales-fulfillment-rate (4 breakdown shapes)
/// and sales/purchase-orders (3 shapes; kind stays a bind serving
/// both metric ids) groups; cancellations, cancellation-value and
/// open-po-receipts are likewise registered, and recent-customer-activity
/// is planned by the Customer 360 dynamic timeline-metric planner.
/// The two WRITE sites are native: the billing-test stripe-status update
/// via the `billing_test_document_status` owner-write kind_sql
/// (`owner_write_postgres.rs`, ledger unit), and the four attachment
/// owner-version steps via the separate WRITES registry below
/// (caller-unit plans, no ledger), byte-identical to the retired literals.
/// Native successor for `commerce_rd_service_parts_posting_entry`. The caller binds `[company_id, branch_id, assignment_id, user_id, role, assignment_version, then (assignment_id, user_id, role) x5]`.
pub const RD_SERVICE_PARTS_POSTING_ENTRY: &str = "commerce_rd_service_parts_posting_entry";
const SQL_SERVICE_PARTS_POSTING_ENTRY: &str = r#"WITH entry_scope AS(SELECT ?::text company_id,?::text branch_id,NULL::text department_id),entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT true FROM entry_scope CROSS JOIN entry_clock WHERE EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignment WHERE id=? AND user_id=? AND company_id=entry_scope.company_id AND role=? AND version=?) AND ((EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id))) OR entry_scope.branch_id IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service-parts-assets' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='service' AND parent.package_version IN (1)))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service' AND purchase.package_version=1))) AND TRUE AND TRUE AND TRUE"#;
const READ_SERVICE_PARTS_POSTING_ENTRY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_SERVICE_PARTS_POSTING_ENTRY,
    sql: SQL_SERVICE_PARTS_POSTING_ENTRY,
    bind_count: 21,
};

/// Native successor for `commerce_rd_sales_goods_posting_document_state`. The caller binds `[company_id]`.
pub const RD_SALES_GOODS_POSTING_DOCUMENT_STATE: &str =
    "commerce_rd_sales_goods_posting_document_state";
const SQL_SALES_GOODS_POSTING_DOCUMENT_STATE: &str = r#"WITH scope AS(SELECT ?::text company_id),warehouses AS MATERIALIZED(SELECT w.id FROM commerce_warehouses w,scope WHERE w.company_id=scope.company_id),orders AS MATERIALIZED(SELECT o.* FROM commerce_orders o,scope WHERE o.company_id=scope.company_id),fulfillments AS MATERIALIZED(SELECT f.* FROM commerce_fulfillments f JOIN orders o ON o.id=f.order_id),lines AS MATERIALIZED(SELECT l.* FROM commerce_order_lines l JOIN orders o ON o.id=l.order_id)
  SELECT EXISTS(SELECT 1 FROM orders) history,
  (EXISTS(SELECT 1 FROM commerce_fulfillment_lines fl JOIN fulfillments f ON f.id=fl.fulfillment_id JOIN lines l ON l.id=fl.order_line_id WHERE l.item_type='stock')
  OR EXISTS(SELECT 1 FROM commerce_goods_valuations v,scope WHERE v.company_id=scope.company_id)
  OR EXISTS(SELECT 1 FROM commerce_stock_moves m JOIN warehouses w ON w.id=m.warehouse_id)
  OR EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN warehouses w ON w.id=s.warehouse_id WHERE s.quantity_milli<>0 OR s.value_minor<>0)
  OR EXISTS(SELECT 1 FROM (SELECT "id","warehouse_id","product_id","quantity_milli","value_minor","created_at","movement_date","source_type","source_id","source_number" FROM inventory_ledger) l JOIN warehouses w ON w.id=l.warehouse_id)
  OR EXISTS(SELECT 1 FROM (SELECT "lot_id","warehouse_id","quantity_milli","value_minor","version" FROM inventory_lot_balances) b JOIN warehouses w ON w.id=b.warehouse_id WHERE b.quantity_milli<>0 OR b.value_minor<>0)) goods,
  jsonb_build_array(
  (SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),
  (SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM lines l),
  (SELECT jsonb_agg(to_jsonb(f) ORDER BY f.id) FROM fulfillments f),
  (SELECT jsonb_agg(to_jsonb(fl) ORDER BY fl.id) FROM commerce_fulfillment_lines fl JOIN fulfillments f ON f.id=fl.fulfillment_id),
  (SELECT jsonb_agg(to_jsonb(v) ORDER BY v.fulfillment_id) FROM commerce_goods_valuations v,scope WHERE v.company_id=scope.company_id),
  (SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM commerce_stock_moves m JOIN warehouses w ON w.id=m.warehouse_id),
  (SELECT jsonb_agg(to_jsonb(s) ORDER BY s.warehouse_id,s.product_id) FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN warehouses w ON w.id=s.warehouse_id),
  (SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM (SELECT "id","warehouse_id","product_id","quantity_milli","value_minor","created_at","movement_date","source_type","source_id","source_number" FROM inventory_ledger) l JOIN warehouses w ON w.id=l.warehouse_id),
  (SELECT jsonb_agg(to_jsonb(b) ORDER BY b.warehouse_id,b.lot_id) FROM (SELECT "lot_id","warehouse_id","quantity_milli","value_minor","version" FROM inventory_lot_balances) b JOIN warehouses w ON w.id=b.warehouse_id))::text image"#;
const READ_SALES_GOODS_POSTING_DOCUMENT_STATE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SALES_GOODS_POSTING_DOCUMENT_STATE,
        sql: SQL_SALES_GOODS_POSTING_DOCUMENT_STATE,
        bind_count: 1,
    };

/// Native successor for `commerce_rd_work_order_access_any`. The caller binds `[company_id, ids_csv, branch_id, branch_id, department_id, department_id, assignment_id, user_id, role] (ANY rewrite; empty guarded by caller ternary)`.
pub const RD_WORK_ORDER_ACCESS_ANY: &str = "commerce_rd_work_order_access_any";
const SQL_WORK_ORDER_ACCESS_ANY: &str = r#"SELECT o.id,o.kind,o.state FROM commerce_orders o WHERE o.company_id=? AND o.id = ANY(string_to_array(?::text,',')) AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=o.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id))"#;
const READ_WORK_ORDER_ACCESS_ANY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_WORK_ORDER_ACCESS_ANY,
    sql: SQL_WORK_ORDER_ACCESS_ANY,
    bind_count: 9,
};

/// Native successor for `commerce_rd_posting_setup_product_entry`. The caller binds `[company_id, assignment_id, user_id, role, assignment_version, then (assignment_id, user_id, role) x3]`.
pub const RD_POSTING_SETUP_PRODUCT_ENTRY: &str = "commerce_rd_posting_setup_product_entry";
const SQL_POSTING_SETUP_PRODUCT_ENTRY: &str = r#"WITH posting_entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
   SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) posting_entry_scope CROSS JOIN posting_entry_clock
   WHERE a.id=? AND a.user_id=? AND a.company_id=posting_entry_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind='holding'
    AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=posting_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=posting_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=posting_entry_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=posting_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=posting_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=posting_entry_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=posting_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=posting_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=posting_entry_scope.department_id)))
    AND TRUE AND TRUE
    AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=posting_entry_scope.company_id AND starts_at<=posting_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=posting_entry_scope.company_id AND retained_at<=posting_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=posting_entry_scope.company_id AND starts_at<=posting_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=posting_entry_scope.company_id AND retained_at<=posting_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))"#;
const READ_POSTING_SETUP_PRODUCT_ENTRY: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_POSTING_SETUP_PRODUCT_ENTRY,
    sql: SQL_POSTING_SETUP_PRODUCT_ENTRY,
    bind_count: 14,
};

/// Native successor for `commerce_rd_exec_metric_sales_fulfillment_rate_default`. The caller binds `scope x5, from, to`.
pub const RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_DEFAULT: &str =
    "commerce_rd_exec_metric_sales_fulfillment_rate_default";
const SQL_EXEC_METRIC_SALES_FULFILLMENT_RATE_DEFAULT: &str = r#"SELECT 'Eligible sales orders' label,count(*) FILTER (WHERE o.state='fulfilled')::text numerator,count(*)::text denominator
      FROM commerce_orders o WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales'
        AND o.state IN ('confirmed','partially_fulfilled','fulfilled') AND o.order_date BETWEEN ? AND ?
        AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id)
      GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_FULFILLMENT_RATE_DEFAULT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_DEFAULT,
        sql: SQL_EXEC_METRIC_SALES_FULFILLMENT_RATE_DEFAULT,
        bind_count: 7,
    };

/// Native successor for `commerce_rd_exec_metric_sales_fulfillment_rate_month`. The caller binds `scope x5, from, to`.
pub const RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_MONTH: &str =
    "commerce_rd_exec_metric_sales_fulfillment_rate_month";
const SQL_EXEC_METRIC_SALES_FULFILLMENT_RATE_MONTH: &str = r#"SELECT substring(o.order_date,1,7) label,count(*) FILTER (WHERE o.state='fulfilled')::text numerator,count(*)::text denominator
      FROM commerce_orders o WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales'
        AND o.state IN ('confirmed','partially_fulfilled','fulfilled') AND o.order_date BETWEEN ? AND ?
        AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id)
      GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_FULFILLMENT_RATE_MONTH: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_MONTH,
        sql: SQL_EXEC_METRIC_SALES_FULFILLMENT_RATE_MONTH,
        bind_count: 7,
    };

/// Native successor for `commerce_rd_exec_metric_sales_fulfillment_rate_status`. The caller binds `scope x5, from, to`.
pub const RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_STATUS: &str =
    "commerce_rd_exec_metric_sales_fulfillment_rate_status";
const SQL_EXEC_METRIC_SALES_FULFILLMENT_RATE_STATUS: &str = r#"SELECT o.state label,count(*) FILTER (WHERE o.state='fulfilled')::text numerator,count(*)::text denominator
      FROM commerce_orders o WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales'
        AND o.state IN ('confirmed','partially_fulfilled','fulfilled') AND o.order_date BETWEEN ? AND ?
        AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id)
      GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_FULFILLMENT_RATE_STATUS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_STATUS,
        sql: SQL_EXEC_METRIC_SALES_FULFILLMENT_RATE_STATUS,
        bind_count: 7,
    };

/// Native successor for `commerce_rd_exec_metric_sales_fulfillment_rate_branch`. The caller binds `scope x5, from, to`.
pub const RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_BRANCH: &str =
    "commerce_rd_exec_metric_sales_fulfillment_rate_branch";
const SQL_EXEC_METRIC_SALES_FULFILLMENT_RATE_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=o.branch_id AND n.company_id=o.company_id),'Company-wide') label,count(*) FILTER (WHERE o.state='fulfilled')::text numerator,count(*)::text denominator
      FROM commerce_orders o WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales'
        AND o.state IN ('confirmed','partially_fulfilled','fulfilled') AND o.order_date BETWEEN ? AND ?
        AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id)
      GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_FULFILLMENT_RATE_BRANCH: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_BRANCH,
        sql: SQL_EXEC_METRIC_SALES_FULFILLMENT_RATE_BRANCH,
        bind_count: 7,
    };

/// Native successor for `commerce_rd_exec_metric_sales_purchase_orders_default`. The caller binds `scope x5, kind, currency, from, to`.
pub const RD_EXEC_METRIC_SALES_PURCHASE_ORDERS_DEFAULT: &str =
    "commerce_rd_exec_metric_sales_purchase_orders_default";
const SQL_EXEC_METRIC_SALES_PURCHASE_ORDERS_DEFAULT: &str = r#"SELECT substring(o.order_date,1,7) label,sum(o.subtotal_minor+o.tax_minor)::text value FROM commerce_orders o WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind=? AND o.currency=? AND o.order_date BETWEEN ? AND ? AND o.state IN ('confirmed','partially_fulfilled','fulfilled') GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_PURCHASE_ORDERS_DEFAULT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_PURCHASE_ORDERS_DEFAULT,
        sql: SQL_EXEC_METRIC_SALES_PURCHASE_ORDERS_DEFAULT,
        bind_count: 9,
    };

/// Native successor for `commerce_rd_exec_metric_sales_purchase_orders_status`. The caller binds `scope x5, kind, currency, from, to`.
pub const RD_EXEC_METRIC_SALES_PURCHASE_ORDERS_STATUS: &str =
    "commerce_rd_exec_metric_sales_purchase_orders_status";
const SQL_EXEC_METRIC_SALES_PURCHASE_ORDERS_STATUS: &str = r#"SELECT o.state label,sum(o.subtotal_minor+o.tax_minor)::text value FROM commerce_orders o WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind=? AND o.currency=? AND o.order_date BETWEEN ? AND ? AND o.state IN ('confirmed','partially_fulfilled','fulfilled') GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_PURCHASE_ORDERS_STATUS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_PURCHASE_ORDERS_STATUS,
        sql: SQL_EXEC_METRIC_SALES_PURCHASE_ORDERS_STATUS,
        bind_count: 9,
    };

/// Native successor for `commerce_rd_exec_metric_sales_purchase_orders_branch`. The caller binds `scope x5, kind, currency, from, to`.
pub const RD_EXEC_METRIC_SALES_PURCHASE_ORDERS_BRANCH: &str =
    "commerce_rd_exec_metric_sales_purchase_orders_branch";
const SQL_EXEC_METRIC_SALES_PURCHASE_ORDERS_BRANCH: &str = r#"SELECT COALESCE((SELECT display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=o.branch_id AND company_id=o.company_id),'Company-wide') label,sum(o.subtotal_minor+o.tax_minor)::text value FROM commerce_orders o WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind=? AND o.currency=? AND o.order_date BETWEEN ? AND ? AND o.state IN ('confirmed','partially_fulfilled','fulfilled') GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_PURCHASE_ORDERS_BRANCH: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_PURCHASE_ORDERS_BRANCH,
        sql: SQL_EXEC_METRIC_SALES_PURCHASE_ORDERS_BRANCH,
        bind_count: 9,
    };

/// Native successor for `commerce_rd_attachment_current_scope_base`. The caller binds `[company_id, branch_id, department_id, ...current.args (16)] no authority, no hrAppointmentVersion`.
pub const RD_ATTACHMENT_CURRENT_SCOPE_BASE: &str = "commerce_rd_attachment_current_scope_base";
const SQL_ATTACHMENT_CURRENT_SCOPE_BASE: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const READ_ATTACHMENT_CURRENT_SCOPE_BASE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ATTACHMENT_CURRENT_SCOPE_BASE,
        sql: SQL_ATTACHMENT_CURRENT_SCOPE_BASE,
        bind_count: 19,
    };

/// Native successor for `commerce_rd_attachment_current_scope_authority`. The caller binds `[company_id, branch_id, department_id, ...current.args (22)] authority, no hr`.
pub const RD_ATTACHMENT_CURRENT_SCOPE_AUTHORITY: &str =
    "commerce_rd_attachment_current_scope_authority";
const SQL_ATTACHMENT_CURRENT_SCOPE_AUTHORITY: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const READ_ATTACHMENT_CURRENT_SCOPE_AUTHORITY: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ATTACHMENT_CURRENT_SCOPE_AUTHORITY,
        sql: SQL_ATTACHMENT_CURRENT_SCOPE_AUTHORITY,
        bind_count: 25,
    };

/// Native successor for `commerce_rd_attachment_current_scope_hr`. The caller binds `[company_id, branch_id, department_id, ...current.args (20)] no authority, hrAppointmentVersion set`.
pub const RD_ATTACHMENT_CURRENT_SCOPE_HR: &str = "commerce_rd_attachment_current_scope_hr";
const SQL_ATTACHMENT_CURRENT_SCOPE_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const READ_ATTACHMENT_CURRENT_SCOPE_HR: NativeCommerceReadStatement = NativeCommerceReadStatement {
    kind: RD_ATTACHMENT_CURRENT_SCOPE_HR,
    sql: SQL_ATTACHMENT_CURRENT_SCOPE_HR,
    bind_count: 23,
};

/// Native successor for `commerce_rd_attachment_current_scope_authority_hr`. The caller binds `[company_id, branch_id, department_id, ...current.args (26)] authority + hr`.
pub const RD_ATTACHMENT_CURRENT_SCOPE_AUTHORITY_HR: &str =
    "commerce_rd_attachment_current_scope_authority_hr";
const SQL_ATTACHMENT_CURRENT_SCOPE_AUTHORITY_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const READ_ATTACHMENT_CURRENT_SCOPE_AUTHORITY_HR: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ATTACHMENT_CURRENT_SCOPE_AUTHORITY_HR,
        sql: SQL_ATTACHMENT_CURRENT_SCOPE_AUTHORITY_HR,
        bind_count: 29,
    };

/// Native successor for `commerce_rd_attachment_source_image_purchase`. The caller binds `[id, company_id] purchase_order/purchase_receipt`.
pub const RD_ATTACHMENT_SOURCE_IMAGE_PURCHASE: &str =
    "commerce_rd_attachment_source_image_purchase";
const SQL_ATTACHMENT_SOURCE_IMAGE_PURCHASE: &str = r#"SELECT jsonb_build_object('order',to_jsonb(o),'warehouse',to_jsonb(w),'lines',(SELECT jsonb_agg(jsonb_build_object('line',to_jsonb(l),'product',to_jsonb(p)) ORDER BY l.id) FROM commerce_order_lines l LEFT JOIN commerce_products p ON p.id=l.product_id AND p.company_id=o.company_id WHERE l.order_id=o.id),
  'fulfillments',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillments child WHERE child.order_id=o.id),'fulfillmentLines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillment_lines child WHERE EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),'evidence',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillment_evidence child WHERE EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),'valuations',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_goods_valuations child WHERE child.company_id=o.company_id AND EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),
  'returns',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_returns child WHERE child.order_id=o.id AND child.company_id=o.company_id),'returnLines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_lines child WHERE EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)),'returnLots',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_lot_allocations child WHERE EXISTS(SELECT 1 FROM commerce_return_lines l JOIN commerce_returns r ON r.id=l.return_id AND r.order_id=o.id AND r.company_id=o.company_id WHERE l.id=child.return_line_id)),'returnMoves',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_stock_moves child WHERE EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)),
  'invoiceCarrying',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_invoice_goods_carrying child WHERE child.company_id=o.company_id AND EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.invoice_id=child.invoice_id AND f.order_id=o.id)),'stock',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_stock child WHERE child.warehouse_id=o.warehouse_id AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id AND l.product_id=child.product_id)))::text image,
  o.id order_id,o.party_id,ARRAY(SELECT invoice_id FROM commerce_fulfillments WHERE order_id=o.id AND invoice_id IS NOT NULL UNION SELECT invoice_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id) invoice_ids,
  ARRAY(SELECT journal_id FROM commerce_fulfillments WHERE order_id=o.id AND journal_id IS NOT NULL UNION SELECT stock_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id UNION SELECT credit_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id UNION SELECT goods_fx_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id) journal_ids,
  ARRAY(SELECT id FROM commerce_order_lines WHERE order_id=o.id) order_line_ids,ARRAY(SELECT l.id FROM commerce_fulfillment_lines l JOIN commerce_fulfillments f ON f.id=l.fulfillment_id WHERE f.order_id=o.id) fulfillment_line_ids,ARRAY(SELECT a.lot_id FROM commerce_return_lot_allocations a JOIN commerce_return_lines l ON l.id=a.return_line_id JOIN commerce_returns r ON r.id=l.return_id AND r.order_id=o.id AND r.company_id=o.company_id) lot_ids
  FROM commerce_orders o  LEFT JOIN commerce_warehouses w ON w.id=o.warehouse_id AND w.company_id=o.company_id WHERE o.id=? AND o.company_id=? AND o.kind='purchase'"#;
const READ_ATTACHMENT_SOURCE_IMAGE_PURCHASE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ATTACHMENT_SOURCE_IMAGE_PURCHASE,
        sql: SQL_ATTACHMENT_SOURCE_IMAGE_PURCHASE,
        bind_count: 2,
    };

/// Native successor for `commerce_rd_attachment_source_image_order`. The caller binds `[id, company_id] commerce_order`.
pub const RD_ATTACHMENT_SOURCE_IMAGE_ORDER: &str = "commerce_rd_attachment_source_image_order";
const SQL_ATTACHMENT_SOURCE_IMAGE_ORDER: &str = r#"SELECT jsonb_build_object('order',to_jsonb(o),'warehouse',to_jsonb(w),'lines',(SELECT jsonb_agg(jsonb_build_object('line',to_jsonb(l),'product',to_jsonb(p)) ORDER BY l.id) FROM commerce_order_lines l LEFT JOIN commerce_products p ON p.id=l.product_id AND p.company_id=o.company_id WHERE l.order_id=o.id),
  'fulfillments',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillments child WHERE child.order_id=o.id),'fulfillmentLines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillment_lines child WHERE EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),'evidence',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillment_evidence child WHERE EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),'valuations',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_goods_valuations child WHERE child.company_id=o.company_id AND EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),
  'returns',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_returns child WHERE child.order_id=o.id AND child.company_id=o.company_id),'returnLines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_lines child WHERE EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)),'returnLots',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_lot_allocations child WHERE EXISTS(SELECT 1 FROM commerce_return_lines l JOIN commerce_returns r ON r.id=l.return_id AND r.order_id=o.id AND r.company_id=o.company_id WHERE l.id=child.return_line_id)),'returnMoves',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_stock_moves child WHERE EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)),
  'invoiceCarrying',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_invoice_goods_carrying child WHERE child.company_id=o.company_id AND EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.invoice_id=child.invoice_id AND f.order_id=o.id)),'stock',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_stock child WHERE child.warehouse_id=o.warehouse_id AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id AND l.product_id=child.product_id)))::text image,
  o.id order_id,o.party_id,ARRAY(SELECT invoice_id FROM commerce_fulfillments WHERE order_id=o.id AND invoice_id IS NOT NULL UNION SELECT invoice_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id) invoice_ids,
  ARRAY(SELECT journal_id FROM commerce_fulfillments WHERE order_id=o.id AND journal_id IS NOT NULL UNION SELECT stock_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id UNION SELECT credit_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id UNION SELECT goods_fx_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id) journal_ids,
  ARRAY(SELECT id FROM commerce_order_lines WHERE order_id=o.id) order_line_ids,ARRAY(SELECT l.id FROM commerce_fulfillment_lines l JOIN commerce_fulfillments f ON f.id=l.fulfillment_id WHERE f.order_id=o.id) fulfillment_line_ids,ARRAY(SELECT a.lot_id FROM commerce_return_lot_allocations a JOIN commerce_return_lines l ON l.id=a.return_line_id JOIN commerce_returns r ON r.id=l.return_id AND r.order_id=o.id AND r.company_id=o.company_id) lot_ids
  FROM commerce_orders o  LEFT JOIN commerce_warehouses w ON w.id=o.warehouse_id AND w.company_id=o.company_id WHERE o.id=? AND o.company_id=?"#;
const READ_ATTACHMENT_SOURCE_IMAGE_ORDER: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ATTACHMENT_SOURCE_IMAGE_ORDER,
        sql: SQL_ATTACHMENT_SOURCE_IMAGE_ORDER,
        bind_count: 2,
    };

/// Native successor for `commerce_rd_attachment_source_image_delivery`. The caller binds `[id, company_id] commerce_order_delivery`.
pub const RD_ATTACHMENT_SOURCE_IMAGE_DELIVERY: &str =
    "commerce_rd_attachment_source_image_delivery";
const SQL_ATTACHMENT_SOURCE_IMAGE_DELIVERY: &str = r#"SELECT jsonb_build_object('order',to_jsonb(o),'warehouse',to_jsonb(w),'lines',(SELECT jsonb_agg(jsonb_build_object('line',to_jsonb(l),'product',to_jsonb(p)) ORDER BY l.id) FROM commerce_order_lines l LEFT JOIN commerce_products p ON p.id=l.product_id AND p.company_id=o.company_id WHERE l.order_id=o.id),
  'fulfillments',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillments child WHERE child.order_id=o.id),'fulfillmentLines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillment_lines child WHERE EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),'evidence',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillment_evidence child WHERE EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),'valuations',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_goods_valuations child WHERE child.company_id=o.company_id AND EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),
  'returns',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_returns child WHERE child.order_id=o.id AND child.company_id=o.company_id),'returnLines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_lines child WHERE EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)),'returnLots',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_lot_allocations child WHERE EXISTS(SELECT 1 FROM commerce_return_lines l JOIN commerce_returns r ON r.id=l.return_id AND r.order_id=o.id AND r.company_id=o.company_id WHERE l.id=child.return_line_id)),'returnMoves',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_stock_moves child WHERE EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)),
  'invoiceCarrying',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_invoice_goods_carrying child WHERE child.company_id=o.company_id AND EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.invoice_id=child.invoice_id AND f.order_id=o.id)),'stock',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_stock child WHERE child.warehouse_id=o.warehouse_id AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id AND l.product_id=child.product_id)))::text image,
  o.id order_id,o.party_id,ARRAY(SELECT invoice_id FROM commerce_fulfillments WHERE order_id=o.id AND invoice_id IS NOT NULL UNION SELECT invoice_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id) invoice_ids,
  ARRAY(SELECT journal_id FROM commerce_fulfillments WHERE order_id=o.id AND journal_id IS NOT NULL UNION SELECT stock_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id UNION SELECT credit_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id UNION SELECT goods_fx_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id) journal_ids,
  ARRAY(SELECT id FROM commerce_order_lines WHERE order_id=o.id) order_line_ids,ARRAY(SELECT l.id FROM commerce_fulfillment_lines l JOIN commerce_fulfillments f ON f.id=l.fulfillment_id WHERE f.order_id=o.id) fulfillment_line_ids,ARRAY(SELECT a.lot_id FROM commerce_return_lot_allocations a JOIN commerce_return_lines l ON l.id=a.return_line_id JOIN commerce_returns r ON r.id=l.return_id AND r.order_id=o.id AND r.company_id=o.company_id) lot_ids
  FROM commerce_orders o  LEFT JOIN commerce_warehouses w ON w.id=o.warehouse_id AND w.company_id=o.company_id WHERE o.id=? AND o.company_id=? AND o.kind='sales'"#;
const READ_ATTACHMENT_SOURCE_IMAGE_DELIVERY: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ATTACHMENT_SOURCE_IMAGE_DELIVERY,
        sql: SQL_ATTACHMENT_SOURCE_IMAGE_DELIVERY,
        bind_count: 2,
    };

/// Native successor for `commerce_rd_attachment_source_image_fulfillment`. The caller binds `[id, company_id] commerce_fulfillment`.
pub const RD_ATTACHMENT_SOURCE_IMAGE_FULFILLMENT: &str =
    "commerce_rd_attachment_source_image_fulfillment";
const SQL_ATTACHMENT_SOURCE_IMAGE_FULFILLMENT: &str = r#"SELECT jsonb_build_object('order',to_jsonb(o),'warehouse',to_jsonb(w),'lines',(SELECT jsonb_agg(jsonb_build_object('line',to_jsonb(l),'product',to_jsonb(p)) ORDER BY l.id) FROM commerce_order_lines l LEFT JOIN commerce_products p ON p.id=l.product_id AND p.company_id=o.company_id WHERE l.order_id=o.id),
  'fulfillments',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillments child WHERE child.order_id=o.id),'fulfillmentLines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillment_lines child WHERE EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),'evidence',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillment_evidence child WHERE EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),'valuations',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_goods_valuations child WHERE child.company_id=o.company_id AND EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),
  'returns',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_returns child WHERE child.order_id=o.id AND child.company_id=o.company_id),'returnLines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_lines child WHERE EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)),'returnLots',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_lot_allocations child WHERE EXISTS(SELECT 1 FROM commerce_return_lines l JOIN commerce_returns r ON r.id=l.return_id AND r.order_id=o.id AND r.company_id=o.company_id WHERE l.id=child.return_line_id)),'returnMoves',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_stock_moves child WHERE EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)),
  'invoiceCarrying',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_invoice_goods_carrying child WHERE child.company_id=o.company_id AND EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.invoice_id=child.invoice_id AND f.order_id=o.id)),'stock',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_stock child WHERE child.warehouse_id=o.warehouse_id AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id AND l.product_id=child.product_id)))::text image,
  o.id order_id,o.party_id,ARRAY(SELECT invoice_id FROM commerce_fulfillments WHERE order_id=o.id AND invoice_id IS NOT NULL UNION SELECT invoice_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id) invoice_ids,
  ARRAY(SELECT journal_id FROM commerce_fulfillments WHERE order_id=o.id AND journal_id IS NOT NULL UNION SELECT stock_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id UNION SELECT credit_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id UNION SELECT goods_fx_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id) journal_ids,
  ARRAY(SELECT id FROM commerce_order_lines WHERE order_id=o.id) order_line_ids,ARRAY(SELECT l.id FROM commerce_fulfillment_lines l JOIN commerce_fulfillments f ON f.id=l.fulfillment_id WHERE f.order_id=o.id) fulfillment_line_ids,ARRAY(SELECT a.lot_id FROM commerce_return_lot_allocations a JOIN commerce_return_lines l ON l.id=a.return_line_id JOIN commerce_returns r ON r.id=l.return_id AND r.order_id=o.id AND r.company_id=o.company_id) lot_ids
  FROM commerce_orders o JOIN commerce_fulfillments selected ON selected.order_id=o.id LEFT JOIN commerce_warehouses w ON w.id=o.warehouse_id AND w.company_id=o.company_id WHERE selected.id=? AND o.company_id=?"#;
const READ_ATTACHMENT_SOURCE_IMAGE_FULFILLMENT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ATTACHMENT_SOURCE_IMAGE_FULFILLMENT,
        sql: SQL_ATTACHMENT_SOURCE_IMAGE_FULFILLMENT,
        bind_count: 2,
    };

/// Native successor for `commerce_rd_attachment_source_image_return`. The caller binds `[id, company_id] commerce_return`.
pub const RD_ATTACHMENT_SOURCE_IMAGE_RETURN: &str = "commerce_rd_attachment_source_image_return";
const SQL_ATTACHMENT_SOURCE_IMAGE_RETURN: &str = r#"SELECT jsonb_build_object('order',to_jsonb(o),'warehouse',to_jsonb(w),'lines',(SELECT jsonb_agg(jsonb_build_object('line',to_jsonb(l),'product',to_jsonb(p)) ORDER BY l.id) FROM commerce_order_lines l LEFT JOIN commerce_products p ON p.id=l.product_id AND p.company_id=o.company_id WHERE l.order_id=o.id),
  'fulfillments',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillments child WHERE child.order_id=o.id),'fulfillmentLines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillment_lines child WHERE EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),'evidence',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_fulfillment_evidence child WHERE EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),'valuations',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_goods_valuations child WHERE child.company_id=o.company_id AND EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)),
  'returns',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_returns child WHERE child.order_id=o.id AND child.company_id=o.company_id),'returnLines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_lines child WHERE EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)),'returnLots',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_lot_allocations child WHERE EXISTS(SELECT 1 FROM commerce_return_lines l JOIN commerce_returns r ON r.id=l.return_id AND r.order_id=o.id AND r.company_id=o.company_id WHERE l.id=child.return_line_id)),'returnMoves',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_return_stock_moves child WHERE EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)),
  'invoiceCarrying',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_invoice_goods_carrying child WHERE child.company_id=o.company_id AND EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.invoice_id=child.invoice_id AND f.order_id=o.id)),'stock',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM commerce_stock child WHERE child.warehouse_id=o.warehouse_id AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id AND l.product_id=child.product_id)))::text image,
  o.id order_id,o.party_id,ARRAY(SELECT invoice_id FROM commerce_fulfillments WHERE order_id=o.id AND invoice_id IS NOT NULL UNION SELECT invoice_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id) invoice_ids,
  ARRAY(SELECT journal_id FROM commerce_fulfillments WHERE order_id=o.id AND journal_id IS NOT NULL UNION SELECT stock_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id UNION SELECT credit_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id UNION SELECT goods_fx_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id) journal_ids,
  ARRAY(SELECT id FROM commerce_order_lines WHERE order_id=o.id) order_line_ids,ARRAY(SELECT l.id FROM commerce_fulfillment_lines l JOIN commerce_fulfillments f ON f.id=l.fulfillment_id WHERE f.order_id=o.id) fulfillment_line_ids,ARRAY(SELECT a.lot_id FROM commerce_return_lot_allocations a JOIN commerce_return_lines l ON l.id=a.return_line_id JOIN commerce_returns r ON r.id=l.return_id AND r.order_id=o.id AND r.company_id=o.company_id) lot_ids
  FROM commerce_orders o JOIN commerce_returns selected ON selected.order_id=o.id AND selected.company_id=o.company_id LEFT JOIN commerce_warehouses w ON w.id=o.warehouse_id AND w.company_id=o.company_id WHERE selected.id=? AND o.company_id=?"#;
const READ_ATTACHMENT_SOURCE_IMAGE_RETURN: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_ATTACHMENT_SOURCE_IMAGE_RETURN,
        sql: SQL_ATTACHMENT_SOURCE_IMAGE_RETURN,
        bind_count: 2,
    };

/// Native successor for `commerce_rd_guard_attachment_file_scope_inventory_prepare`. The caller binds `[(assignment_id,user_id,role) x1, company_id, branch_id, department_id] permissions=[inventory.prepare]`.
pub const RD_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE: &str =
    "commerce_rd_guard_attachment_file_scope_inventory_prepare";
const SQL_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE: &str = r#"(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=commerce_file_scope.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_file_scope)"#;
const READ_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE,
        sql: SQL_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE,
        bind_count: 6,
    };

/// Native successor for `commerce_rd_guard_attachment_file_scope_inventory_prepare_purchase`. The caller binds `[(assignment_id,user_id,role) x2, company_id, branch_id, department_id] permissions=[inventory.prepare,commerce.purchase]`.
pub const RD_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE_PURCHASE: &str =
    "commerce_rd_guard_attachment_file_scope_inventory_prepare_purchase";
const SQL_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE_PURCHASE: &str = r#"(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=commerce_file_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.purchase')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=commerce_file_scope.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_file_scope)"#;
const READ_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE_PURCHASE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE_PURCHASE,
        sql: SQL_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE_PURCHASE,
        bind_count: 9,
    };

/// Native successor for `commerce_rd_guard_attachment_file_scope_purchase`. The caller binds `[(assignment_id,user_id,role) x1, company_id, branch_id, department_id] permissions=[commerce.purchase]`.
pub const RD_GUARD_ATTACHMENT_FILE_SCOPE_PURCHASE: &str =
    "commerce_rd_guard_attachment_file_scope_purchase";
const SQL_GUARD_ATTACHMENT_FILE_SCOPE_PURCHASE: &str = r#"(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.purchase')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=commerce_file_scope.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_file_scope)"#;
const READ_GUARD_ATTACHMENT_FILE_SCOPE_PURCHASE: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ATTACHMENT_FILE_SCOPE_PURCHASE,
        sql: SQL_GUARD_ATTACHMENT_FILE_SCOPE_PURCHASE,
        bind_count: 6,
    };

/// Native successor for `commerce_rd_guard_attachment_file_scope_sales`. The caller binds `[(assignment_id,user_id,role) x1, company_id, branch_id, department_id] permissions=[commerce.sales]`.
pub const RD_GUARD_ATTACHMENT_FILE_SCOPE_SALES: &str =
    "commerce_rd_guard_attachment_file_scope_sales";
const SQL_GUARD_ATTACHMENT_FILE_SCOPE_SALES: &str = r#"(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.sales')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=commerce_file_scope.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_file_scope)"#;
const READ_GUARD_ATTACHMENT_FILE_SCOPE_SALES: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_GUARD_ATTACHMENT_FILE_SCOPE_SALES,
        sql: SQL_GUARD_ATTACHMENT_FILE_SCOPE_SALES,
        bind_count: 6,
    };

/// Native successor for `commerce_rd_exec_metric_sales_cancellations_default`. The caller binds `scope x5, from_ms, to_ms`.
pub const RD_EXEC_METRIC_SALES_CANCELLATIONS_DEFAULT: &str =
    "commerce_rd_exec_metric_sales_cancellations_default";
const SQL_EXEC_METRIC_SALES_CANCELLATIONS_DEFAULT: &str = r#"SELECT 'Cancelled sales orders' label,count(*)::text value FROM commerce_orders o
      WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales' AND o.state='cancelled' 
        AND o.updated_at>=? AND o.updated_at<? GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_CANCELLATIONS_DEFAULT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_CANCELLATIONS_DEFAULT,
        sql: SQL_EXEC_METRIC_SALES_CANCELLATIONS_DEFAULT,
        bind_count: 7,
    };

/// Native successor for `commerce_rd_exec_metric_sales_cancellations_month`. The caller binds `scope x5, from_ms, to_ms`.
pub const RD_EXEC_METRIC_SALES_CANCELLATIONS_MONTH: &str =
    "commerce_rd_exec_metric_sales_cancellations_month";
const SQL_EXEC_METRIC_SALES_CANCELLATIONS_MONTH: &str = r#"SELECT to_char(to_timestamp(o.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM commerce_orders o
      WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales' AND o.state='cancelled' 
        AND o.updated_at>=? AND o.updated_at<? GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_CANCELLATIONS_MONTH: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_CANCELLATIONS_MONTH,
        sql: SQL_EXEC_METRIC_SALES_CANCELLATIONS_MONTH,
        bind_count: 7,
    };

/// Native successor for `commerce_rd_exec_metric_sales_cancellations_branch`. The caller binds `scope x5, from_ms, to_ms`.
pub const RD_EXEC_METRIC_SALES_CANCELLATIONS_BRANCH: &str =
    "commerce_rd_exec_metric_sales_cancellations_branch";
const SQL_EXEC_METRIC_SALES_CANCELLATIONS_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=o.branch_id AND n.company_id=o.company_id),'Company-wide') label,count(*)::text value FROM commerce_orders o
      WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales' AND o.state='cancelled' 
        AND o.updated_at>=? AND o.updated_at<? GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_CANCELLATIONS_BRANCH: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_CANCELLATIONS_BRANCH,
        sql: SQL_EXEC_METRIC_SALES_CANCELLATIONS_BRANCH,
        bind_count: 7,
    };

/// Native successor for `commerce_rd_exec_metric_sales_cancellation_value_default`. The caller binds `scope x5, currency, from_ms, to_ms`.
pub const RD_EXEC_METRIC_SALES_CANCELLATION_VALUE_DEFAULT: &str =
    "commerce_rd_exec_metric_sales_cancellation_value_default";
const SQL_EXEC_METRIC_SALES_CANCELLATION_VALUE_DEFAULT: &str = r#"SELECT 'Confirmed cancellation value' label,sum(o.subtotal_minor::numeric+o.tax_minor::numeric)::text value FROM commerce_orders o
      WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales' AND o.state='cancelled' AND o.approved_by IS NOT NULL AND o.currency=?
        AND o.updated_at>=? AND o.updated_at<? GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_CANCELLATION_VALUE_DEFAULT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_CANCELLATION_VALUE_DEFAULT,
        sql: SQL_EXEC_METRIC_SALES_CANCELLATION_VALUE_DEFAULT,
        bind_count: 8,
    };

/// Native successor for `commerce_rd_exec_metric_sales_cancellation_value_month`. The caller binds `scope x5, currency, from_ms, to_ms`.
pub const RD_EXEC_METRIC_SALES_CANCELLATION_VALUE_MONTH: &str =
    "commerce_rd_exec_metric_sales_cancellation_value_month";
const SQL_EXEC_METRIC_SALES_CANCELLATION_VALUE_MONTH: &str = r#"SELECT to_char(to_timestamp(o.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,sum(o.subtotal_minor::numeric+o.tax_minor::numeric)::text value FROM commerce_orders o
      WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales' AND o.state='cancelled' AND o.approved_by IS NOT NULL AND o.currency=?
        AND o.updated_at>=? AND o.updated_at<? GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_CANCELLATION_VALUE_MONTH: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_CANCELLATION_VALUE_MONTH,
        sql: SQL_EXEC_METRIC_SALES_CANCELLATION_VALUE_MONTH,
        bind_count: 8,
    };

/// Native successor for `commerce_rd_exec_metric_sales_cancellation_value_branch`. The caller binds `scope x5, currency, from_ms, to_ms`.
pub const RD_EXEC_METRIC_SALES_CANCELLATION_VALUE_BRANCH: &str =
    "commerce_rd_exec_metric_sales_cancellation_value_branch";
const SQL_EXEC_METRIC_SALES_CANCELLATION_VALUE_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=o.branch_id AND n.company_id=o.company_id),'Company-wide') label,sum(o.subtotal_minor::numeric+o.tax_minor::numeric)::text value FROM commerce_orders o
      WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='sales' AND o.state='cancelled' AND o.approved_by IS NOT NULL AND o.currency=?
        AND o.updated_at>=? AND o.updated_at<? GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_SALES_CANCELLATION_VALUE_BRANCH: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_SALES_CANCELLATION_VALUE_BRANCH,
        sql: SQL_EXEC_METRIC_SALES_CANCELLATION_VALUE_BRANCH,
        bind_count: 8,
    };

/// Native successor for `commerce_rd_exec_metric_open_po_receipts_default`. The caller binds `scope x5, from, to`.
pub const RD_EXEC_METRIC_OPEN_PO_RECEIPTS_DEFAULT: &str =
    "commerce_rd_exec_metric_open_po_receipts_default";
const SQL_EXEC_METRIC_OPEN_PO_RECEIPTS_DEFAULT: &str = r#"SELECT 'Open PO receipts' label,count(*)::text value FROM commerce_orders o
      WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='purchase' AND o.state IN ('confirmed','partially_fulfilled')
        AND o.due_date BETWEEN ? AND ?
        AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id AND l.quantity_milli>l.fulfilled_milli)
      GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_OPEN_PO_RECEIPTS_DEFAULT: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_OPEN_PO_RECEIPTS_DEFAULT,
        sql: SQL_EXEC_METRIC_OPEN_PO_RECEIPTS_DEFAULT,
        bind_count: 7,
    };

/// Native successor for `commerce_rd_exec_metric_open_po_receipts_month`. The caller binds `scope x5, from, to`.
pub const RD_EXEC_METRIC_OPEN_PO_RECEIPTS_MONTH: &str =
    "commerce_rd_exec_metric_open_po_receipts_month";
const SQL_EXEC_METRIC_OPEN_PO_RECEIPTS_MONTH: &str = r#"SELECT substring(o.due_date,1,7) label,count(*)::text value FROM commerce_orders o
      WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='purchase' AND o.state IN ('confirmed','partially_fulfilled')
        AND o.due_date BETWEEN ? AND ?
        AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id AND l.quantity_milli>l.fulfilled_milli)
      GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_OPEN_PO_RECEIPTS_MONTH: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_OPEN_PO_RECEIPTS_MONTH,
        sql: SQL_EXEC_METRIC_OPEN_PO_RECEIPTS_MONTH,
        bind_count: 7,
    };

/// Native successor for `commerce_rd_exec_metric_open_po_receipts_status`. The caller binds `scope x5, from, to`.
pub const RD_EXEC_METRIC_OPEN_PO_RECEIPTS_STATUS: &str =
    "commerce_rd_exec_metric_open_po_receipts_status";
const SQL_EXEC_METRIC_OPEN_PO_RECEIPTS_STATUS: &str = r#"SELECT o.state label,count(*)::text value FROM commerce_orders o
      WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='purchase' AND o.state IN ('confirmed','partially_fulfilled')
        AND o.due_date BETWEEN ? AND ?
        AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id AND l.quantity_milli>l.fulfilled_milli)
      GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_OPEN_PO_RECEIPTS_STATUS: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_OPEN_PO_RECEIPTS_STATUS,
        sql: SQL_EXEC_METRIC_OPEN_PO_RECEIPTS_STATUS,
        bind_count: 7,
    };

/// Native successor for `commerce_rd_exec_metric_open_po_receipts_branch`. The caller binds `scope x5, from, to`.
pub const RD_EXEC_METRIC_OPEN_PO_RECEIPTS_BRANCH: &str =
    "commerce_rd_exec_metric_open_po_receipts_branch";
const SQL_EXEC_METRIC_OPEN_PO_RECEIPTS_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=o.branch_id AND n.company_id=o.company_id),'Company-wide') label,count(*)::text value FROM commerce_orders o
      WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind='purchase' AND o.state IN ('confirmed','partially_fulfilled')
        AND o.due_date BETWEEN ? AND ?
        AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id AND l.quantity_milli>l.fulfilled_milli)
      GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_OPEN_PO_RECEIPTS_BRANCH: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_EXEC_METRIC_OPEN_PO_RECEIPTS_BRANCH,
        sql: SQL_EXEC_METRIC_OPEN_PO_RECEIPTS_BRANCH,
        bind_count: 7,
    };

/// Borrowed Customer 360 dynamic timeline-metric kind (month grouping) passed
/// as `("commerce", kind)` by the executive drilldown for
/// `recent-customer-activity`. Deliberately not a `STATEMENTS` entry: its SQL
/// and bind count vary with the five axis flags the Customer 360 planner
/// consumes, which are absent from drilldown `values`, so it stays fail-closed
/// here (`read_statement` returns `None`) until composition routes it with flags.
pub const RD_C360_TIMELINE_METRIC_MONTH: &str = "c360_rd_timeline_metric_month";
/// Borrowed Customer 360 dynamic timeline-metric kind (source grouping); same
/// exclusion as `RD_C360_TIMELINE_METRIC_MONTH`.
pub const RD_C360_TIMELINE_METRIC_SOURCE: &str = "c360_rd_timeline_metric_source";

/// Native successor for `commerce_rd_posting_setup_product_entry_scheduled` (production scheduled form: no
/// engineering attestation, unbuilt-artifact FALSE acceptance segments).
/// The caller gates on the exact scheduled predicate forms and dispatches
/// built/engineering renders to their sibling dynamic kinds; any other
/// shape fails closed in TypeScript and never reaches this registry.
/// Binds `[company_id, assignment_id, user_id, role, assignment_version, then (assignment_id, user_id, role) x3]`.
pub const RD_POSTING_SETUP_PRODUCT_ENTRY_SCHEDULED: &str =
    "commerce_rd_posting_setup_product_entry_scheduled";
const SQL_POSTING_SETUP_PRODUCT_ENTRY_SCHEDULED: &str = r#"WITH posting_entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
   SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) posting_entry_scope CROSS JOIN posting_entry_clock
   WHERE a.id=? AND a.user_id=? AND a.company_id=posting_entry_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind='holding'
    AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=posting_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=posting_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=posting_entry_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=posting_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=posting_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=posting_entry_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=posting_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=posting_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=posting_entry_scope.department_id)))
    AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=posting_entry_scope.company_id AND f.module_id='procurement' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=posting_entry_scope.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))
    AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=posting_entry_scope.company_id AND starts_at<=posting_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=posting_entry_scope.company_id AND retained_at<=posting_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=posting_entry_scope.company_id AND starts_at<=posting_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=posting_entry_scope.company_id AND retained_at<=posting_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))"#;
const READ_POSTING_SETUP_PRODUCT_ENTRY_SCHEDULED: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_POSTING_SETUP_PRODUCT_ENTRY_SCHEDULED,
        sql: SQL_POSTING_SETUP_PRODUCT_ENTRY_SCHEDULED,
        bind_count: 14,
    };

/// Native successor for `commerce_rd_service_parts_posting_entry_scheduled` (production scheduled form: no
/// engineering attestation, unbuilt-artifact FALSE acceptance segments).
/// Built/engineering renders resolve to the sibling dynamic kinds; no
/// TypeScript fallback SQL remains. Binds `[company_id, branch_id, assignment_id, user_id, role, assignment_version, then (assignment_id, user_id, role) x5]`.
pub const RD_SERVICE_PARTS_POSTING_ENTRY_SCHEDULED: &str =
    "commerce_rd_service_parts_posting_entry_scheduled";
const SQL_SERVICE_PARTS_POSTING_ENTRY_SCHEDULED: &str = r#"WITH entry_scope AS(SELECT ?::text company_id,?::text branch_id,NULL::text department_id),entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT true FROM entry_scope CROSS JOIN entry_clock WHERE EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignment WHERE id=? AND user_id=? AND company_id=entry_scope.company_id AND role=? AND version=?) AND ((EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id))) OR entry_scope.branch_id IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service-parts-assets' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='service' AND parent.package_version IN (1)))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service' AND purchase.package_version=1))) AND FALSE AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=entry_scope.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=entry_scope.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))"#;
const READ_SERVICE_PARTS_POSTING_ENTRY_SCHEDULED: NativeCommerceReadStatement =
    NativeCommerceReadStatement {
        kind: RD_SERVICE_PARTS_POSTING_ENTRY_SCHEDULED,
        sql: SQL_SERVICE_PARTS_POSTING_ENTRY_SCHEDULED,
        bind_count: 21,
    };

const STATEMENTS: &[NativeCommerceReadStatement] = &[
    READ_PMS_WAREHOUSE_ACTIVE,
    READ_PMS_SETTINGS_EXISTS,
    READ_SALES_EDITOR_PRODUCTS,
    READ_SALES_EDITOR_WAREHOUSES,
    READ_POS_STARTUP_WAREHOUSES,
    READ_POS_STARTUP_PRODUCTS,
    READ_SETTINGS_BY_COMPANY,
    READ_CURRENCY_BY_COMPANY,
    READ_POSTING_MAPPING_STATE,
    READ_PRODUCT_PAGE_ROWS,
    READ_PRODUCT_MASTER_ROWS,
    READ_PRODUCT_ACTIVE,
    READ_PRODUCT_ACTIVE_OPTIONS,
    READ_PRODUCT_MASTER_DETAIL,
    READ_PRODUCT_POINT,
    READ_COUNT_ACTIVE_STOCK_PRODUCTS,
    READ_COUNT_ACTIVE_PRODUCTS,
    READ_WAREHOUSE_PAGE_ROWS,
    READ_WAREHOUSE_MASTER_ROWS,
    READ_WAREHOUSE_ACTIVE,
    READ_WAREHOUSES_ACTIVE,
    READ_WAREHOUSE_BRANCH_ACTIVE,
    READ_HOSPITALITY_SETUP_COMMERCE,
    READ_HOSPITALITY_SETUP_PRODUCTS,
    READ_HOSPITALITY_SETUP_STOCK,
    READ_POS_CORE_CATALOG_PRODUCT,
    READ_EXPENSE_SETTINGS_IMAGE,
    READ_MFG_EXISTING_SETTINGS_IMAGE,
    READ_EXPENSE_RECEIPT_IMAGE,
    READ_EXPENSE_RECEIPT_SOURCE_IMAGE,
    READ_MFG_EXISTING_RECEIPT_IMAGE,
    READ_SUPPORT_ORDER_SOURCE_IMAGE,
    READ_CRM_ORDER_SOURCE_IMAGE,
    READ_BILLING_TEST_FINANCE_SCHEMA,
    READ_MFG_EXISTING_POSTING_SCHEMA,
    READ_LEGACY_ATTACHMENT_SCOPE,
    READ_EXPENSE_PREREQUISITE_SETTINGS_SOURCE,
    READ_POS_PRODUCT_VERSION,
    READ_POS_PRODUCT_IMAGE,
    READ_LANDED_COST_RECEIPT_LINES,
    READ_LANDED_COST_POSTING_CONFIG,
    READ_TRANSIT_ACTIVE_LOCATION,
    READ_TRANSIT_PRODUCT_VERSION,
    READ_GUARD_WAREHOUSE_PRODUCT_ACTIVE,
    READ_GUARD_RETURN_LINE_REMAINING,
    READ_GUARD_ORDER_LINE_FULFILLABLE,
    READ_GUARD_FULFILLMENT_INVOICE_ABSENT,
    READ_GUARD_RETURN_REQUESTED_VERSION,
    READ_GUARD_PRODUCT_ACTIVE_VERSION,
    READ_GUARD_PRODUCT_COMPANY_ACTIVE,
    READ_GUARD_WAREHOUSE_VERSION_ACTIVE,
    READ_GUARD_WAREHOUSE_COMPANY_ACTIVE,
    READ_GUARD_WAREHOUSE_BRANCH_VERSION_ACTIVE,
    READ_GUARD_PRODUCT_COMPANY_VERSION,
    READ_GUARD_WAREHOUSE_COMPANY_BRANCH_VERSION,
    READ_GUARD_STOCK_ABSENT,
    READ_GUARD_STOCK_VERSION,
    READ_GUARD_STOCK_SNAPSHOT,
    READ_GUARD_STOCK_ISSUE,
    READ_GUARD_STOCK_RESERVE_AVAILABILITY,
    READ_GUARD_STOCK_WAREHOUSE_EMPTY,
    READ_BILLING_CORRECTION_EXTERNAL_CREDIT,
    READ_GUARD_REFUND_CASH_ACCOUNT,
    READ_GUARD_REFUND_FOREIGN_CREDIT,
    READ_SERVICE_REFUND_CASH_OWNER_SHAPE,
    READ_POS_WAREHOUSES_ALL,
    READ_POS_WAREHOUSE_BY_ID_ACTIVE,
    READ_POS_ACTIVE_PRODUCT_COUNT,
    READ_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE,
    READ_SALES_NOTIFICATION_LINES,
    READ_PURCHASE_CONTROL_ORDER,
    READ_PURCHASE_CONTROL_INVOICE,
    READ_PURCHASE_CONTROL_RETURN_LINES,
    READ_INITIAL_COUNT_WAREHOUSES,
    READ_INITIAL_COUNT_STOCK_PRODUCT,
    READ_PMS_PRODUCT_OPTIONS,
    READ_PMS_WAREHOUSE_ID,
    READ_PMS_PRODUCT_WAREHOUSE_SCOPE,
    READ_ATTACHMENT_PRODUCT_IMAGE,
    READ_EXEC_SALES_ORDERS_EVIDENCE,
    READ_EXEC_SALES_CANCELLATIONS_EVIDENCE,
    READ_EXEC_SALES_CANCELLATION_VALUE_EVIDENCE,
    READ_EXEC_SALES_FULFILLMENT_EVIDENCE,
    READ_POLICY_PURCHASE_RECEIPT,
    READ_POLICY_FULFILLMENT,
    READ_POLICY_PRODUCT,
    READ_POSTING_PREREQUISITE_STATE,
    READ_INVENTORY_ATTACHMENT_WAREHOUSES,
    READ_INVENTORY_ATTACHMENT_PRODUCTS,
    READ_INVENTORY_ATTACHMENT_STOCK,
    READ_INVENTORY_ATTACHMENT_RECEIPT,
    READ_WORKSPACE_ORDER_EXISTS,
    READ_ORDER_BY_SOURCE_ID,
    READ_ORDER_LINE_BY_ORDER,
    READ_RD_ORDER_READ_HISTORY,
    READ_RD_ORDER_READ_FULFILLMENT_EVIDENCE,
    READ_RD_ORDER_READ_CUSTOMER_NOTIFICATIONS,
    READ_RD_ORDER_READ_NOTIFICATION_SETTINGS,
    READ_FULFILLMENT_LINE_SOURCE,
    READ_RETURN_FULFILLMENT_LINE_TOTALS,
    READ_RETURN_ALLOCATION_TOTALS,
    READ_RETURN_LINES_EVIDENCE,
    READ_FULFILLMENT_BY_ORDER,
    READ_ORDER_LINE_PRODUCT,
    READ_ORDER_LINE_FULFILLMENT_TOTALS,
    READ_FULFILLMENT,
    READ_FULFILLMENT_TOTALS,
    READ_FULFILLMENT_ORDER_ID,
    READ_PRODUCTION_PRODUCTS,
    READ_PRODUCTION_DEMAND_SOURCES,
    READ_PRODUCTION_DEMAND_SOURCE,
    READ_PRODUCTION_INCOMING_SUPPLY,
    READ_TRANSFER_ACTIVE_WAREHOUSES,
    READ_FLOW_SERVICE_ORDER,
    READ_FLOW_FULFILLMENT_PENDING,
    READ_FLOW_DEFINITIONS_READY,
    READ_FLOW_DEFINITIONS_STOCK_GL,
    READ_FLOW_PARENT,
    READ_ORDER_ATTACHMENT_PURCHASE,
    READ_ORDER_ATTACHMENT_QUOTE_SALES,
    READ_POLICY_SALES_DELIVERY,
    READ_POLICY_PURCHASE_ORDER,
    READ_FULFILLMENT_CURRENT,
    READ_RETURN_STOCK_LINES,
    READ_RETURN_VERSION_BY_COMPANY,
    READ_ORDER_STATE_VERSION,
    READ_PRODUCT_SOURCE_IMAGE,
    READ_PRODUCT_CREATE_RECEIPT,
    READ_SERVICE_PRODUCTS,
    READ_GUARD_FULFILLMENT_ORDER_VERSION,
    READ_GUARD_ORDER_CONFIRMED_VERSION,
    READ_GUARD_SALES_SOURCE_ORDER,
    READ_GUARD_RETURN_CREDIT_CAPACITY,
    READ_GUARD_RETURN_VERSION,
    READ_POSTING_RECEIPT,
    READ_POSTING_RECEIPT_RECORD,
    READ_MFG_INITIALIZED_RECEIPT,
    READ_COMMAND_RECEIPT,
    READ_FLOW_ASSIGN_RECEIPT,
    READ_GUARD_POSTING_ABSENT,
    READ_POSTING_HISTORY_STATE,
    READ_STOCK_BY_WAREHOUSE_PRODUCT,
    READ_SERVICE_REFUND_CASH_ACCOUNTS,
    READ_REFUND_CASH_ACCOUNTS,
    READ_SERVICE_REFUND_CASH_SOURCE,
    READ_GUARD_SERVICE_REFUND_CASH_SOURCE,
    READ_RECORD_SOURCE_ORDER,
    READ_GUARD_RECORD_SOURCE_ORDER,
    READ_MASTER_PRODUCT_SOURCE,
    READ_MASTER_WAREHOUSE_SOURCE,
    READ_WORK_REFERENCE_ORDERS,
    READ_GUARD_MFG_INVENTORY_MAPPING,
    READ_GUARD_MFG_FUNCTIONAL_CURRENCY,
    READ_INVOICE_GOODS_CARRYING,
    READ_GUARD_INVOICE_GOODS_CARRYING,
    READ_WORK_FULFILLMENTS_ROWS,
    READ_QUALITY_ORIGIN_ROW,
    READ_LANDED_COST_RECEIPT,
    READ_SUPPLIER_BILL_RECEIPT_IDS,
    READ_SUPPLIER_BILL_RECEIPT_IDS_ACTIVE,
    READ_INITIAL_STOCK_SOURCE,
    READ_MFG_INITIAL_STOCK_SOURCE,
    READ_SERVICE_INITIAL_STOCK_SOURCE,
    READ_POS_INITIAL_STOCK_SOURCE,
    READ_GUARD_ORDER_STATE,
    READ_GUARD_ORDER_STATES,
    READ_PURCHASE_REQUEST_ORDER_ROWS,
    READ_GUARD_PURCHASE_ORDER_VERSION,
    READ_GUARD_RETURN_INVOICE_UNREJECTED,
    READ_GUARD_RETURN_PENDING_APPROVED,
    READ_RETURN_CREDIT_ACCOUNT_TOTALS,
    READ_BILLING_TEST_ENTRY,
    READ_BILLING_TEST_SOURCE_KEY,
    READ_BILLING_TEST_TOTALS,
    READ_BILLING_TEST_BALANCE,
    READ_POLICY_COMMERCE_ORDER,
    READ_POLICY_COMMERCE_ORDER_DELIVERY,
    READ_POLICY_COMMERCE_RETURN,
    READ_POLICY_PURCHASE_ORDER_DESCRIPTOR,
    READ_ATTACHMENT_WITNESS_ORDER,
    READ_ATTACHMENT_WITNESS_FULFILLMENT,
    READ_ATTACHMENT_WITNESS_RETURN,
    READ_GUARD_ATTACHMENT_SOURCE_ORDER,
    READ_GUARD_ATTACHMENT_SOURCE_FULFILLMENT,
    READ_GUARD_ATTACHMENT_SOURCE_RETURN,
    READ_STOCK_AVAILABLE_ROWS,
    READ_STOCK_SERVICE_ROW,
    READ_GUARD_STOCK_AVAILABLE,
    READ_COUNT_STOCK_OPTIONS,
    READ_TRANSFER_STOCK_AVAILABLE,
    READ_TRANSFER_STOCK_SOURCE,
    READ_GUARD_TRANSFER_STOCK_SNAPSHOT,
    READ_PRODUCTION_STOCK_AVAILABLE,
    READ_PURCHASE_SOURCE_ORDER,
    READ_PURCHASE_SOURCE_FULFILLMENT,
    READ_PURCHASE_SOURCE_RETURN,
    READ_PURCHASE_SOURCE_INVOICE,
    READ_PURCHASE_SCOPE_ALLOWED,
    READ_PURCHASE_STOCK_LINES,
    READ_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION,
    READ_GUARD_ATTACHMENT_PRODUCT_VERSION,
    READ_GUARD_ATTACHMENT_ORDER_VERSION,
    READ_GUARD_ATTACHMENT_RETURN_VERSION,
    READ_SALES_ORDER_WORK_ROWS,
    READ_SALES_DELIVERY_NOTIFICATION_FACTS,
    READ_COMMERCE_ORDERS_PAGE,
    READ_ORDERS_PAGE_ROWS,
    READ_EMPLOYEE_REQUEST_ORDER,
    READ_SERVICE_PARTS_POSTING_ENTRY,
    READ_SALES_GOODS_POSTING_DOCUMENT_STATE,
    READ_WORK_ORDER_ACCESS_ANY,
    READ_POSTING_SETUP_PRODUCT_ENTRY,
    READ_EXEC_METRIC_SALES_FULFILLMENT_RATE_DEFAULT,
    READ_EXEC_METRIC_SALES_FULFILLMENT_RATE_MONTH,
    READ_EXEC_METRIC_SALES_FULFILLMENT_RATE_STATUS,
    READ_EXEC_METRIC_SALES_FULFILLMENT_RATE_BRANCH,
    READ_EXEC_METRIC_SALES_PURCHASE_ORDERS_DEFAULT,
    READ_EXEC_METRIC_SALES_PURCHASE_ORDERS_STATUS,
    READ_EXEC_METRIC_SALES_PURCHASE_ORDERS_BRANCH,
    READ_ATTACHMENT_CURRENT_SCOPE_BASE,
    READ_ATTACHMENT_CURRENT_SCOPE_AUTHORITY,
    READ_ATTACHMENT_CURRENT_SCOPE_HR,
    READ_ATTACHMENT_CURRENT_SCOPE_AUTHORITY_HR,
    READ_ATTACHMENT_SOURCE_IMAGE_PURCHASE,
    READ_ATTACHMENT_SOURCE_IMAGE_ORDER,
    READ_ATTACHMENT_SOURCE_IMAGE_DELIVERY,
    READ_ATTACHMENT_SOURCE_IMAGE_FULFILLMENT,
    READ_ATTACHMENT_SOURCE_IMAGE_RETURN,
    READ_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE,
    READ_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE_PURCHASE,
    READ_GUARD_ATTACHMENT_FILE_SCOPE_PURCHASE,
    READ_GUARD_ATTACHMENT_FILE_SCOPE_SALES,
    READ_EXEC_METRIC_SALES_CANCELLATIONS_DEFAULT,
    READ_EXEC_METRIC_SALES_CANCELLATIONS_MONTH,
    READ_EXEC_METRIC_SALES_CANCELLATIONS_BRANCH,
    READ_EXEC_METRIC_SALES_CANCELLATION_VALUE_DEFAULT,
    READ_EXEC_METRIC_SALES_CANCELLATION_VALUE_MONTH,
    READ_EXEC_METRIC_SALES_CANCELLATION_VALUE_BRANCH,
    READ_EXEC_METRIC_OPEN_PO_RECEIPTS_DEFAULT,
    READ_EXEC_METRIC_OPEN_PO_RECEIPTS_MONTH,
    READ_EXEC_METRIC_OPEN_PO_RECEIPTS_STATUS,
    READ_EXEC_METRIC_OPEN_PO_RECEIPTS_BRANCH,
    READ_POSTING_SETUP_PRODUCT_ENTRY_SCHEDULED,
    READ_SERVICE_PARTS_POSTING_ENTRY_SCHEDULED,
    READ_DEDUPE_RETURNS_PENDING_REFUND_COUNT,
];

/// Resolve an allow-listed owner read kind. Any unregistered kind fails closed.
pub fn read_statement(kind: &str) -> Option<&'static NativeCommerceReadStatement> {
    // Route-exposed validated fragment channel: after the standalone-read
    // registry misses, an owner source-fragment kind resolves here with its
    // exact (zero) bind count, so the mounted command-plan route returns the
    // Rust-owned fragment text for TypeScript composite consumers. Unknown
    // kinds fail closed; `STATEMENTS` census is unchanged.
    STATEMENTS
        .iter()
        .find(|statement| statement.kind == kind)
        .or_else(|| source_fragment(kind))
}

pub fn is_guard_kind(kind: &str) -> bool {
    kind.starts_with("commerce_rd_guard_")
}

/// Owner-owned caller-unit write plans for Commerce (run-20261209-g5-lead-r2
/// commerce fix wave). Separate from the read registry above, exactly as the
/// Projects `projects_write_attachment_version_step` precedent: the mounted
/// `commerce/command-plan` route's write branch resolves these kinds and the
/// caller executes the planned statement on its own already-open unit at
/// batch time. No receipt/audit/outbox ledger is touched and row counts stay
/// unchecked, byte-identical to the retired literals' batch semantics. The
/// statement is holding-scoped (the route target is the holding; the binds
/// carry no company predicate, byte-identical to the retired literal).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeWriteStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub scope: &'static str,
}

/// Native successor of the TypeScript `ownerVersionStep` attachment version
/// step for now, target id, expected version (commerce_order/commerce_order_delivery); 3 binds.
pub const WRITE_ATTACHMENT_ORDER_VERSION_STEP: &str =
    "commerce_write_attachment_order_version_step";
const SQL_WRITE_ATTACHMENT_ORDER_VERSION_STEP: &str =
    "UPDATE commerce_orders SET version=version+1,updated_at=? WHERE id=? AND version=?";
const WRITE_ATTACHMENT_ORDER_VERSION_STEP_STATEMENT: NativeWriteStatement = NativeWriteStatement {
    kind: WRITE_ATTACHMENT_ORDER_VERSION_STEP,
    sql: SQL_WRITE_ATTACHMENT_ORDER_VERSION_STEP,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `ownerVersionStep` attachment version
/// step for now, target id, expected version (purchase_order); 3 binds.
pub const WRITE_ATTACHMENT_PURCHASE_ORDER_VERSION_STEP: &str =
    "commerce_write_attachment_purchase_order_version_step";
const SQL_WRITE_ATTACHMENT_PURCHASE_ORDER_VERSION_STEP: &str = "UPDATE commerce_orders SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='purchase'";
const WRITE_ATTACHMENT_PURCHASE_ORDER_VERSION_STEP_STATEMENT: NativeWriteStatement =
    NativeWriteStatement {
        kind: WRITE_ATTACHMENT_PURCHASE_ORDER_VERSION_STEP,
        sql: SQL_WRITE_ATTACHMENT_PURCHASE_ORDER_VERSION_STEP,
        bind_count: 3,
        scope: "holding",
    };

/// Native successor of the TypeScript `ownerVersionStep` attachment version
/// step for now, target id, expected version (commerce_return); 3 binds.
pub const WRITE_ATTACHMENT_RETURN_VERSION_STEP: &str =
    "commerce_write_attachment_return_version_step";
const SQL_WRITE_ATTACHMENT_RETURN_VERSION_STEP: &str =
    "UPDATE commerce_returns SET version=version+1,updated_at=? WHERE id=? AND version=?";
const WRITE_ATTACHMENT_RETURN_VERSION_STEP_STATEMENT: NativeWriteStatement = NativeWriteStatement {
    kind: WRITE_ATTACHMENT_RETURN_VERSION_STEP,
    sql: SQL_WRITE_ATTACHMENT_RETURN_VERSION_STEP,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `ownerVersionStep` attachment version
/// step for target id, expected version (product); 2 binds.
pub const WRITE_ATTACHMENT_PRODUCT_VERSION_STEP: &str =
    "commerce_write_attachment_product_version_step";
const SQL_WRITE_ATTACHMENT_PRODUCT_VERSION_STEP: &str =
    "UPDATE commerce_products SET version=version+1 WHERE id=? AND version=?";
const WRITE_ATTACHMENT_PRODUCT_VERSION_STEP_STATEMENT: NativeWriteStatement =
    NativeWriteStatement {
        kind: WRITE_ATTACHMENT_PRODUCT_VERSION_STEP,
        sql: SQL_WRITE_ATTACHMENT_PRODUCT_VERSION_STEP,
        bind_count: 2,
        scope: "holding",
    };
const WRITES: &[NativeWriteStatement] = &[
    WRITE_ATTACHMENT_ORDER_VERSION_STEP_STATEMENT,
    WRITE_ATTACHMENT_PURCHASE_ORDER_VERSION_STEP_STATEMENT,
    WRITE_ATTACHMENT_RETURN_VERSION_STEP_STATEMENT,
    WRITE_ATTACHMENT_PRODUCT_VERSION_STEP_STATEMENT,
];

/// Whether a kind is an allow-listed owner write (never a read).
#[cfg(test)]
pub fn is_write(kind: &str) -> bool {
    write_statement(kind).is_some()
}

/// Resolve an allow-listed owner write kind. Any unregistered kind —
/// including every read/guard kind — fails closed.
pub fn write_statement(kind: &str) -> Option<&'static NativeWriteStatement> {
    WRITES.iter().find(|statement| statement.kind == kind)
}

/// Allow-listed native Commerce dynamic built kind `commerce_rd_posting_setup_product_entry_built`: template
/// with the compiled-artifact software-version stamp substituted by the
/// planner. Fails closed on an unbuilt artifact. 14 binds.
pub const RD_POSTING_SETUP_PRODUCT_ENTRY_BUILT: &str =
    "commerce_rd_posting_setup_product_entry_built";
const TEMPLATE_POSTING_SETUP_PRODUCT_ENTRY_BUILT: &str = r#"WITH posting_entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
   SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) posting_entry_scope CROSS JOIN posting_entry_clock
   WHERE a.id=? AND a.user_id=? AND a.company_id=posting_entry_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind='holding'
    AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=posting_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=posting_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=posting_entry_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=posting_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=posting_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=posting_entry_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=posting_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=posting_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=posting_entry_scope.department_id)))
    AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=posting_entry_scope.company_id AND f.module_id='procurement' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=posting_entry_scope.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END))
    AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=posting_entry_scope.company_id AND starts_at<=posting_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=posting_entry_scope.company_id AND retained_at<=posting_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=posting_entry_scope.company_id AND starts_at<=posting_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=posting_entry_scope.company_id AND retained_at<=posting_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))"#;

/// Allow-listed native Commerce dynamic built kind `commerce_rd_service_parts_posting_entry_built`: template
/// with the compiled-artifact software-version stamp substituted by the
/// planner. Fails closed on an unbuilt artifact. 21 binds.
pub const RD_SERVICE_PARTS_POSTING_ENTRY_BUILT: &str =
    "commerce_rd_service_parts_posting_entry_built";
const TEMPLATE_SERVICE_PARTS_POSTING_ENTRY_BUILT: &str = r#"WITH entry_scope AS(SELECT ?::text company_id,?::text branch_id,NULL::text department_id),entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT true FROM entry_scope CROSS JOIN entry_clock WHERE EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignment WHERE id=? AND user_id=? AND company_id=entry_scope.company_id AND role=? AND version=?) AND ((EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id))) OR entry_scope.branch_id IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service-parts-assets' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='service' AND parent.package_version IN (1)))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service' AND purchase.package_version=1))) AND FALSE AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=entry_scope.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=entry_scope.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END))"#;

/// Software version stamped into the compiled artifact, read from the same
/// release-artifact.json the TypeScript predicate imports (PMS precedent).
pub fn release_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<serde_json::Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

/// Plan one dynamic built posting-entry kind: substitute the compiled
/// artifact stamp into the template. Fails closed when the artifact is
/// unbuilt or the bind count mismatches.
pub fn plan_commerce_built(
    kind: &str,
    values: &[serde_json::Value],
) -> Option<(String, Vec<serde_json::Value>)> {
    plan_commerce_built_with_artifact(kind, values, release_version())
}

/// Plan one dynamic built posting-entry kind against an explicit artifact
/// stamp (route passes the compiled release version; tests pass fixtures).
pub fn plan_commerce_built_with_artifact(
    kind: &str,
    values: &[serde_json::Value],
    artifact: &str,
) -> Option<(String, Vec<serde_json::Value>)> {
    let template = match kind {
        RD_POSTING_SETUP_PRODUCT_ENTRY_BUILT => TEMPLATE_POSTING_SETUP_PRODUCT_ENTRY_BUILT,
        RD_SERVICE_PARTS_POSTING_ENTRY_BUILT => TEMPLATE_SERVICE_PARTS_POSTING_ENTRY_BUILT,
        _ => return None,
    };
    if artifact == "unbuilt" {
        return None;
    }
    if values.len() != template.matches('?').count() {
        return None;
    }
    Some((
        template.replace("__COMMERCE_RELEASE__", artifact),
        values.to_vec(),
    ))
}

/// Allow-listed native Commerce dynamic engineering kind `commerce_rd_posting_setup_product_entry_eng`:
/// template assembled by the planner from compact literals (run, fingerprint,
/// manifest, identity kind, roster entries) plus its compiled stamp.
pub const RD_POSTING_SETUP_PRODUCT_ENTRY_ENG: &str = "commerce_rd_posting_setup_product_entry_eng";
const TEMPLATE_POSTING_SETUP_PRODUCT_ENTRY_ENG: &str = r#"WITH posting_entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
   SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) posting_entry_scope CROSS JOIN posting_entry_clock
   WHERE a.id=? AND a.user_id=? AND a.company_id=posting_entry_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind='holding'
    AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=posting_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=posting_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=posting_entry_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=posting_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=posting_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=posting_entry_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=posting_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=posting_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=posting_entry_scope.department_id)))
    AND (SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='procurement' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) OR (__ENG_IDENTITY__ AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='__ENG_RUN__' AND engineering.source_fingerprint='__ENG_FP__' AND engineering.software_version='__COMMERCE_RELEASE__' AND engineering.release_manifest_sha256='__ENG_MANIFEST__' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT posting_entry_scope.company_id::text company_id) engineering_subject) AND (SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) OR (__ENG_IDENTITY__ AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='__ENG_RUN__' AND engineering.source_fingerprint='__ENG_FP__' AND engineering.software_version='__COMMERCE_RELEASE__' AND engineering.release_manifest_sha256='__ENG_MANIFEST__' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT posting_entry_scope.company_id::text company_id) engineering_subject)
    AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=posting_entry_scope.company_id AND starts_at<=posting_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=posting_entry_scope.company_id AND retained_at<=posting_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=posting_entry_scope.company_id AND starts_at<=posting_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=posting_entry_scope.company_id AND retained_at<=posting_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))"#;

/// Allow-listed native Commerce dynamic engineering kind `commerce_rd_service_parts_posting_entry_eng`:
/// template assembled by the planner from compact literals (run, fingerprint,
/// manifest, identity kind, roster entries) plus its compiled stamp.
pub const RD_SERVICE_PARTS_POSTING_ENTRY_ENG: &str = "commerce_rd_service_parts_posting_entry_eng";
const TEMPLATE_SERVICE_PARTS_POSTING_ENTRY_ENG: &str = r#"WITH entry_scope AS(SELECT ?::text company_id,?::text branch_id,NULL::text department_id),entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT true FROM entry_scope CROSS JOIN entry_clock WHERE EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignment WHERE id=? AND user_id=? AND company_id=entry_scope.company_id AND role=? AND version=?) AND ((EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id))) OR entry_scope.branch_id IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=entry_scope.department_id)))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service-parts-assets' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='service' AND parent.package_version IN (1)))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=entry_scope.company_id AND starts_at<=entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=entry_scope.company_id AND retained_at<=entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service' AND purchase.package_version=1))) AND (SELECT (FALSE OR (__ENG_IDENTITY__ AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='__ENG_RUN__' AND engineering.source_fingerprint='__ENG_FP__' AND engineering.software_version='__COMMERCE_RELEASE__' AND engineering.release_manifest_sha256='__ENG_MANIFEST__' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT entry_scope.company_id::text company_id) engineering_subject) AND (SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) OR (__ENG_IDENTITY__ AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='__ENG_RUN__' AND engineering.source_fingerprint='__ENG_FP__' AND engineering.software_version='__COMMERCE_RELEASE__' AND engineering.release_manifest_sha256='__ENG_MANIFEST__' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT entry_scope.company_id::text company_id) engineering_subject) AND (SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__COMMERCE_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) OR (__ENG_IDENTITY__ AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='__ENG_RUN__' AND engineering.source_fingerprint='__ENG_FP__' AND engineering.software_version='__COMMERCE_RELEASE__' AND engineering.release_manifest_sha256='__ENG_MANIFEST__' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT entry_scope.company_id::text company_id) engineering_subject)"#;

fn is_lower_hex(value: &str, len: usize) -> bool {
    value.chars().count() == len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn eng_identity(
    kind: &str,
    run: &str,
    ms: Option<u64>,
    entries_str: Option<&str>,
) -> Option<String> {
    match kind {
        "db" => {
            if ms.is_some() || entries_str.is_some() {
                return None;
            }
            Some(format!(
                "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
            ))
        }
        "roster" => {
            let ms = ms?;
            if ms == 0 || ms > 9007199254740991 {
                return None;
            }
            let entries_str = entries_str?;
            let mut tokens: Vec<&str> = Vec::new();
            let mut oids: Vec<u64> = Vec::new();
            let mut rendered: Vec<String> = Vec::new();
            for pair in entries_str.split(',') {
                let (token, oid_str) = pair.split_once(':')?;
                if !is_lower_hex(token, 32) || tokens.contains(&token) {
                    return None;
                }
                let oid: u64 = oid_str.parse().ok()?;
                if oid == 0 || oid > 4294967295 || oid.to_string() != oid_str || oids.contains(&oid)
                {
                    return None;
                }
                tokens.push(token);
                oids.push(oid);
                rendered.push(format!(
                    "(d.datname='erpx_dev_rust_{token}' AND d.oid={oid}::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:{token}')"
                ));
            }
            if rendered.len() != 3 {
                return None;
            }
            Some(format!(
                "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint={ms} AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ({})))",
                rendered.join(" OR ")
            ))
        }
        _ => None,
    }
}

/// Plan one dynamic engineering posting-entry kind from compact literals:
/// values are `[binds..., run, fingerprint, manifest, identityKind]` plus
/// `[postmasterStartedMs, "token:oid,..."]` for roster identity. The
/// artifact stamp must equal `release-{fingerprint}` (fail-closed unbuilt).
pub fn plan_commerce_eng_with_artifact(
    kind: &str,
    values: &[serde_json::Value],
    artifact: &str,
) -> Option<(String, Vec<serde_json::Value>)> {
    let template = match kind {
        RD_POSTING_SETUP_PRODUCT_ENTRY_ENG => TEMPLATE_POSTING_SETUP_PRODUCT_ENTRY_ENG,
        RD_SERVICE_PARTS_POSTING_ENTRY_ENG => TEMPLATE_SERVICE_PARTS_POSTING_ENTRY_ENG,
        _ => return None,
    };
    let binds = template.matches('?').count();
    if values.len() < binds + 4 {
        return None;
    }
    let run = values[binds].as_str()?;
    let fingerprint = values[binds + 1].as_str()?;
    let manifest = values[binds + 2].as_str()?;
    let identity_kind = values[binds + 3].as_str()?;
    if !is_lower_hex(run, 12) || !is_lower_hex(fingerprint, 64) || !is_lower_hex(manifest, 64) {
        return None;
    }
    if artifact != format!("release-{fingerprint}") {
        return None;
    }
    let (ms, entries_str) = match identity_kind {
        "db" => {
            if values.len() != binds + 4 {
                return None;
            }
            (None, None)
        }
        "roster" => {
            if values.len() != binds + 6 {
                return None;
            }
            (
                Some(values[binds + 4].as_u64()?),
                Some(values[binds + 5].as_str()?),
            )
        }
        _ => return None,
    };
    let identity = eng_identity(identity_kind, run, ms, entries_str)?;
    let sql = template
        .replace("__COMMERCE_RELEASE__", artifact)
        .replace("__ENG_IDENTITY__", &identity)
        .replace("__ENG_RUN__", run)
        .replace("__ENG_FP__", fingerprint)
        .replace("__ENG_MANIFEST__", manifest);
    if sql.matches('?').count() != binds
        || sql.contains("__ENG_")
        || sql.contains("__COMMERCE_RELEASE__")
    {
        return None;
    }
    Some((sql, values[..binds].to_vec()))
}

/// Route wrapper using the compiled artifact stamp.
pub fn plan_commerce_eng(
    kind: &str,
    values: &[serde_json::Value],
) -> Option<(String, Vec<serde_json::Value>)> {
    plan_commerce_eng_with_artifact(kind, values, release_version())
}

/// Allow-listed Commercial purchase boundary dynamic kind: assertion
/// evaluation shell (company bind only; capability/purpose select the
/// predicate the planner substitutes).
pub const RD_PURCHASE_ASSERTION_EVAL: &str = "purchase.assertion-eval";
/// Allow-listed Commercial purchase boundary dynamic kind: shadow
/// observation shell (company, capability, purpose binds).
pub const RD_PURCHASE_OBSERVATION_EVAL: &str = "purchase.observation-eval";

/// Byte-identical Commercial purchase-assertion shell (owner JSON contract).
const SQL_PURCHASE_ASSERTION_SHELL: &str = r#"WITH purchase_scope AS MATERIALIZED (SELECT ?::text company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now) SELECT CASE WHEN ${predicate} THEN 1 ELSE 0 END ok FROM purchase_scope"#;
/// Byte-identical Commercial purchase-observation shell (owner JSON contract).
const SQL_PURCHASE_OBSERVATION_SHELL: &str = r#"WITH purchase_scope AS MATERIALIZED (SELECT ?::text company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now) SELECT true commercial_purchase_observation,purchase_scope.company_id,?::text capability,?::text purpose,${predicate} allowed,purchase_scope.now observed_at,
    COALESCE((SELECT jsonb_agg(jsonb_build_object('companyId',g.company_id,'packageId',g.package_id,'packageVersion',g.package_version,'state',g.state,'startsAt',g.starts_at,'endsAt',g.ends_at,'version',g.version)) FROM company_package_grants g WHERE g.company_id=purchase_scope.company_id),'[]'::jsonb) grants,
    COALESCE((SELECT jsonb_agg(jsonb_build_object('companyId',h.company_id,'packageId',h.package_id,'packageVersion',h.package_version,'sourceGrantVersion',h.source_grant_version,'sourceEventId',h.source_event_id,'retainedAt',h.retained_at)) FROM company_package_history_rights h WHERE h.company_id=purchase_scope.company_id),'[]'::jsonb) history FROM purchase_scope"#;

struct DynamicPackage {
    id: String,
    version: i64,
    visible: Vec<String>,
    included: Vec<String>,
    dependencies: Vec<String>,
}

fn dynamic_catalogue() -> &'static [DynamicPackage] {
    static CATALOGUE: std::sync::OnceLock<Vec<DynamicPackage>> = std::sync::OnceLock::new();
    CATALOGUE
        .get_or_init(|| {
            let document: serde_json::Value = serde_json::from_str(include_str!(
                "../../../../commercial/server/resources/packages.v1.json"
            ))
            .expect("commercial catalogue contract must be valid JSON");
            let strings = |value: &serde_json::Value| -> Vec<String> {
                value
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            document
                .get("packages")
                .and_then(serde_json::Value::as_array)
                .expect("commercial catalogue packages")
                .iter()
                .map(|package| DynamicPackage {
                    id: package
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    version: package
                        .get("version")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or_default(),
                    visible: package
                        .get("visibleCapabilities")
                        .map(strings)
                        .unwrap_or_default(),
                    included: package
                        .get("includedCapabilities")
                        .map(strings)
                        .unwrap_or_default(),
                    dependencies: package.get("dependencies").map(strings).unwrap_or_default(),
                })
                .collect()
        })
        .as_slice()
}

fn sql_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn source_probe(
    source: &str,
    alias: &str,
    clause: &str,
    version_predicate: &str,
    tail: &str,
) -> String {
    format!("EXISTS(SELECT 1 FROM {source} {alias} WHERE {clause}{version_predicate}{tail})")
}

fn source_projection(source: &str, company: &str, predicate: &str) -> String {
    format!(
        "SELECT package_id,package_version FROM {source} WHERE company_id={company} AND {predicate}"
    )
}

/// Byte-exact port of the TypeScript `purchasedCapabilityPredicate` over
/// caller-supplied code-owned identifier expressions. A capability outside
/// the closed catalogue set renders `FALSE`, as the TypeScript builder does.
fn render_dynamic_predicate(company: &str, now: &str, capability: &str, purpose: &str) -> String {
    let catalogue = dynamic_catalogue();
    let candidates: Vec<&DynamicPackage> = catalogue
        .iter()
        .filter(|definition| {
            definition
                .visible
                .iter()
                .chain(definition.included.iter())
                .any(|value| value == capability)
        })
        .collect();
    if candidates.is_empty() {
        return "FALSE".to_owned();
    }
    let versions_of = |id: &str| -> String {
        catalogue
            .iter()
            .filter(|definition| definition.id == id)
            .map(|definition| definition.version.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    let render_candidate = |definition: &DynamicPackage| -> String {
        let mut out = String::from("(");
        if purpose == "history" {
            let sources = format!(
                "{}\n      UNION {}",
                source_projection(
                    "company_package_grants",
                    company,
                    &format!("starts_at<={now} AND state<>'inactive'"),
                ),
                source_projection(
                    "company_package_history_rights",
                    company,
                    &format!(
                        "retained_at<={now}\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''"
                    ),
                ),
            );
            out.push_str(&source_probe(
                &format!("({sources})"),
                "purchase",
                &format!(
                    "purchase.package_id={} AND purchase.package_version",
                    sql_literal(&definition.id)
                ),
                &format!("={}", definition.version),
                "",
            ));
            for dependency in &definition.dependencies {
                out.push_str(" AND ");
                out.push_str(&source_probe(
                    &format!("({sources})"),
                    "parent",
                    &format!(
                        "parent.package_id={} AND parent.package_version",
                        sql_literal(dependency)
                    ),
                    &format!(" IN ({})", versions_of(dependency)),
                    "",
                ));
            }
        } else {
            let available = |alias: &str| -> String {
                let mut text = format!("{alias}.starts_at<={now}");
                if purpose == "new-work" {
                    text.push_str(&format!(
                        " AND {alias}.state='active' AND ({alias}.ends_at IS NULL OR {alias}.ends_at>{now})"
                    ));
                } else {
                    text.push_str(&format!(" AND {alias}.state<>'inactive'"));
                }
                text
            };
            out.push_str(&source_probe(
                "company_package_grants",
                "purchase",
                &format!(
                    "purchase.company_id={company} AND purchase.package_id={} AND purchase.package_version",
                    sql_literal(&definition.id)
                ),
                &format!("={}", definition.version),
                &format!(" AND {}", available("purchase")),
            ));
            for dependency in &definition.dependencies {
                out.push_str(" AND ");
                out.push_str(&source_probe(
                    "company_package_grants",
                    "parent",
                    &format!(
                        "parent.company_id={company} AND parent.package_id={} AND parent.package_version",
                        sql_literal(dependency)
                    ),
                    &format!(" IN ({})", versions_of(dependency)),
                    &format!(" AND {}", available("parent")),
                ));
            }
        }
        out.push(')');
        out
    };
    format!(
        "({})",
        candidates
            .iter()
            .map(|definition| render_candidate(definition))
            .collect::<Vec<_>>()
            .join(" OR ")
    )
}

/// Purchased-capability predicate over code-owned identifier expressions
/// (`company`, `now`), for owner scope fragments such as the records
/// source scope. Unknown capabilities render `FALSE`.
pub(crate) fn capability_predicate_for(
    company: &str,
    now: &str,
    capability: &str,
    purpose: &str,
) -> String {
    render_dynamic_predicate(company, now, capability, purpose)
}

/// `purchasedCapabilityPredicate` over the fixed `purchase_scope`
/// expression. Returns None for capabilities outside the closed catalogue
/// set or unknown purposes.
fn dynamic_predicate(capability: &str, purpose: &str) -> Option<String> {
    if !matches!(purpose, "history" | "new-work" | "settle-existing") {
        return None;
    }
    let rendered = render_dynamic_predicate(
        "purchase_scope.company_id",
        "purchase_scope.now",
        capability,
        purpose,
    );
    if rendered == "FALSE" {
        return None;
    }
    Some(rendered)
}

/// Plan one Commercial purchase-boundary dynamic kind. Values are
/// `[companyId, capability, purpose]`; the returned binds are the shell's
/// positional binds in order. Unknown kinds, capabilities or purposes and
/// malformed values fail closed.
pub fn plan_commerce_dynamic(
    kind: &str,
    values: &[serde_json::Value],
) -> Option<(String, Vec<serde_json::Value>)> {
    let (shell, bind_indexes): (&str, &[usize]) = match kind {
        RD_PURCHASE_ASSERTION_EVAL => (SQL_PURCHASE_ASSERTION_SHELL, &[0]),
        RD_PURCHASE_OBSERVATION_EVAL => (SQL_PURCHASE_OBSERVATION_SHELL, &[0, 1, 2]),
        _ => return None,
    };
    if values.len() != 3 {
        return None;
    }
    let company = values[0].as_str()?;
    let capability = values[1].as_str()?;
    let purpose = values[2].as_str()?;
    if company.is_empty() || company.chars().count() > 200 {
        return None;
    }
    let predicate = dynamic_predicate(capability, purpose)?;
    if shell.matches("${predicate}").count() != 1 {
        return None;
    }
    let sql = shell.replace("${predicate}", &predicate);
    let binds: Vec<serde_json::Value> = bind_indexes
        .iter()
        .map(|index| values[*index].clone())
        .collect();
    if sql.matches('?').count() != binds.len() {
        return None;
    }
    Some((sql, binds))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn owner_reads_are_owner_authored_select_only_with_exact_binds() {
        let expected = [
            (RD_PMS_WAREHOUSE_ACTIVE, SQL_PMS_WAREHOUSE_ACTIVE, 1usize),
            (RD_PMS_SETTINGS_EXISTS, SQL_PMS_SETTINGS_EXISTS, 1usize),
            (RD_SALES_EDITOR_PRODUCTS, SQL_SALES_EDITOR_PRODUCTS, 1usize),
            (
                RD_SALES_EDITOR_WAREHOUSES,
                SQL_SALES_EDITOR_WAREHOUSES,
                3usize,
            ),
            (
                RD_POS_STARTUP_WAREHOUSES,
                SQL_POS_STARTUP_WAREHOUSES,
                3usize,
            ),
            (RD_POS_STARTUP_PRODUCTS, SQL_POS_STARTUP_PRODUCTS, 1usize),
            (RD_SETTINGS_BY_COMPANY, SQL_SETTINGS_BY_COMPANY, 1usize),
            (RD_CURRENCY_BY_COMPANY, SQL_CURRENCY_BY_COMPANY, 1usize),
            (RD_POSTING_MAPPING_STATE, SQL_POSTING_MAPPING_STATE, 1usize),
            (RD_PRODUCT_PAGE_ROWS, SQL_PRODUCT_PAGE_ROWS, 1usize),
            (RD_PRODUCT_MASTER_ROWS, SQL_PRODUCT_MASTER_ROWS, 1usize),
            (RD_PRODUCT_ACTIVE, SQL_PRODUCT_ACTIVE, 2usize),
            (
                RD_PRODUCT_ACTIVE_OPTIONS,
                SQL_PRODUCT_ACTIVE_OPTIONS,
                1usize,
            ),
            (RD_PRODUCT_MASTER_DETAIL, SQL_PRODUCT_MASTER_DETAIL, 2usize),
            (RD_PRODUCT_POINT, SQL_PRODUCT_POINT, 2usize),
            (
                RD_COUNT_ACTIVE_STOCK_PRODUCTS,
                SQL_COUNT_ACTIVE_STOCK_PRODUCTS,
                1usize,
            ),
            (RD_COUNT_ACTIVE_PRODUCTS, SQL_COUNT_ACTIVE_PRODUCTS, 1usize),
            (RD_WAREHOUSE_PAGE_ROWS, SQL_WAREHOUSE_PAGE_ROWS, 3usize),
            (RD_WAREHOUSE_MASTER_ROWS, SQL_WAREHOUSE_MASTER_ROWS, 3usize),
            (RD_WAREHOUSE_ACTIVE, SQL_WAREHOUSE_ACTIVE, 4usize),
            (RD_WAREHOUSES_ACTIVE, SQL_WAREHOUSES_ACTIVE, 3usize),
            (
                RD_WAREHOUSE_BRANCH_ACTIVE,
                SQL_WAREHOUSE_BRANCH_ACTIVE,
                2usize,
            ),
            (
                RD_HOSPITALITY_SETUP_COMMERCE,
                SQL_HOSPITALITY_SETUP_COMMERCE,
                1usize,
            ),
            (
                RD_HOSPITALITY_SETUP_PRODUCTS,
                SQL_HOSPITALITY_SETUP_PRODUCTS,
                1usize,
            ),
            (
                RD_HOSPITALITY_SETUP_STOCK,
                SQL_HOSPITALITY_SETUP_STOCK,
                2usize,
            ),
            (
                RD_POS_CORE_CATALOG_PRODUCT,
                SQL_POS_CORE_CATALOG_PRODUCT,
                3usize,
            ),
            (
                RD_EXPENSE_SETTINGS_IMAGE,
                SQL_EXPENSE_SETTINGS_IMAGE,
                1usize,
            ),
            (
                RD_MFG_EXISTING_SETTINGS_IMAGE,
                SQL_MFG_EXISTING_SETTINGS_IMAGE,
                1usize,
            ),
            (RD_EXPENSE_RECEIPT_IMAGE, SQL_EXPENSE_RECEIPT_IMAGE, 5usize),
            (
                RD_EXPENSE_RECEIPT_SOURCE_IMAGE,
                SQL_EXPENSE_RECEIPT_SOURCE_IMAGE,
                3usize,
            ),
            (
                RD_MFG_EXISTING_RECEIPT_IMAGE,
                SQL_MFG_EXISTING_RECEIPT_IMAGE,
                5usize,
            ),
            (
                RD_SUPPORT_ORDER_SOURCE_IMAGE,
                SQL_SUPPORT_ORDER_SOURCE_IMAGE,
                2usize,
            ),
            (
                RD_CRM_ORDER_SOURCE_IMAGE,
                SQL_CRM_ORDER_SOURCE_IMAGE,
                2usize,
            ),
            (
                RD_BILLING_TEST_FINANCE_SCHEMA,
                SQL_BILLING_TEST_FINANCE_SCHEMA,
                0usize,
            ),
            (
                RD_MFG_EXISTING_POSTING_SCHEMA,
                SQL_MFG_EXISTING_POSTING_SCHEMA,
                0usize,
            ),
            (
                RD_LEGACY_ATTACHMENT_SCOPE,
                SQL_LEGACY_ATTACHMENT_SCOPE,
                1usize,
            ),
            (
                RD_EXPENSE_PREREQUISITE_SETTINGS_SOURCE,
                SQL_EXPENSE_PREREQUISITE_SETTINGS_SOURCE,
                1usize,
            ),
            (RD_POS_PRODUCT_VERSION, SQL_POS_PRODUCT_VERSION, 2usize),
            (RD_POS_PRODUCT_IMAGE, SQL_POS_PRODUCT_IMAGE, 2usize),
            (
                RD_LANDED_COST_RECEIPT_LINES,
                SQL_LANDED_COST_RECEIPT_LINES,
                1usize,
            ),
            (
                RD_LANDED_COST_POSTING_CONFIG,
                SQL_LANDED_COST_POSTING_CONFIG,
                1usize,
            ),
            (
                RD_TRANSIT_ACTIVE_LOCATION,
                SQL_TRANSIT_ACTIVE_LOCATION,
                3usize,
            ),
            (
                RD_TRANSIT_PRODUCT_VERSION,
                SQL_TRANSIT_PRODUCT_VERSION,
                3usize,
            ),
            (
                RD_GUARD_WAREHOUSE_PRODUCT_ACTIVE,
                SQL_GUARD_WAREHOUSE_PRODUCT_ACTIVE,
                3usize,
            ),
            (
                RD_GUARD_RETURN_LINE_REMAINING,
                SQL_GUARD_RETURN_LINE_REMAINING,
                4usize,
            ),
            (
                RD_GUARD_ORDER_LINE_FULFILLABLE,
                SQL_GUARD_ORDER_LINE_FULFILLABLE,
                3usize,
            ),
            (
                RD_GUARD_FULFILLMENT_INVOICE_ABSENT,
                SQL_GUARD_FULFILLMENT_INVOICE_ABSENT,
                2usize,
            ),
            (
                RD_GUARD_RETURN_REQUESTED_VERSION,
                SQL_GUARD_RETURN_REQUESTED_VERSION,
                3usize,
            ),
            (
                RD_GUARD_PRODUCT_ACTIVE_VERSION,
                SQL_GUARD_PRODUCT_ACTIVE_VERSION,
                2usize,
            ),
            (
                RD_GUARD_PRODUCT_COMPANY_ACTIVE,
                SQL_GUARD_PRODUCT_COMPANY_ACTIVE,
                2usize,
            ),
            (
                RD_GUARD_WAREHOUSE_VERSION_ACTIVE,
                SQL_GUARD_WAREHOUSE_VERSION_ACTIVE,
                2usize,
            ),
            (
                RD_GUARD_WAREHOUSE_COMPANY_ACTIVE,
                SQL_GUARD_WAREHOUSE_COMPANY_ACTIVE,
                2usize,
            ),
            (
                RD_GUARD_WAREHOUSE_BRANCH_VERSION_ACTIVE,
                SQL_GUARD_WAREHOUSE_BRANCH_VERSION_ACTIVE,
                4usize,
            ),
            (
                RD_GUARD_PRODUCT_COMPANY_VERSION,
                SQL_GUARD_PRODUCT_COMPANY_VERSION,
                3usize,
            ),
            (
                RD_GUARD_WAREHOUSE_COMPANY_BRANCH_VERSION,
                SQL_GUARD_WAREHOUSE_COMPANY_BRANCH_VERSION,
                4usize,
            ),
            (RD_GUARD_STOCK_ABSENT, SQL_GUARD_STOCK_ABSENT, 2usize),
            (RD_GUARD_STOCK_VERSION, SQL_GUARD_STOCK_VERSION, 3usize),
            (RD_GUARD_STOCK_SNAPSHOT, SQL_GUARD_STOCK_SNAPSHOT, 5usize),
            (RD_GUARD_STOCK_ISSUE, SQL_GUARD_STOCK_ISSUE, 5usize),
            (
                RD_GUARD_STOCK_RESERVE_AVAILABILITY,
                SQL_GUARD_STOCK_RESERVE_AVAILABILITY,
                5usize,
            ),
            (
                RD_GUARD_STOCK_WAREHOUSE_EMPTY,
                SQL_GUARD_STOCK_WAREHOUSE_EMPTY,
                1usize,
            ),
            (
                RD_BILLING_CORRECTION_EXTERNAL_CREDIT,
                SQL_BILLING_CORRECTION_EXTERNAL_CREDIT,
                1usize,
            ),
            (
                RD_GUARD_REFUND_CASH_ACCOUNT,
                SQL_GUARD_REFUND_CASH_ACCOUNT,
                5usize,
            ),
            (
                RD_GUARD_REFUND_FOREIGN_CREDIT,
                SQL_GUARD_REFUND_FOREIGN_CREDIT,
                2usize,
            ),
            (
                RD_SERVICE_REFUND_CASH_OWNER_SHAPE,
                SQL_SERVICE_REFUND_CASH_OWNER_SHAPE,
                2usize,
            ),
            (RD_POS_WAREHOUSES_ALL, SQL_POS_WAREHOUSES_ALL, 3usize),
            (
                RD_POS_WAREHOUSE_BY_ID_ACTIVE,
                SQL_POS_WAREHOUSE_BY_ID_ACTIVE,
                2usize,
            ),
            (RD_ORDERS_PAGE_ROWS, SQL_ORDERS_PAGE_ROWS, 14usize),
            (
                RD_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE,
                SQL_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE,
                1usize,
            ),
            (
                RD_SALES_NOTIFICATION_LINES,
                SQL_SALES_NOTIFICATION_LINES,
                1usize,
            ),
            (
                RD_PURCHASE_CONTROL_ORDER,
                SQL_PURCHASE_CONTROL_ORDER,
                1usize,
            ),
            (
                RD_PURCHASE_CONTROL_INVOICE,
                SQL_PURCHASE_CONTROL_INVOICE,
                1usize,
            ),
            (
                RD_PURCHASE_CONTROL_RETURN_LINES,
                SQL_PURCHASE_CONTROL_RETURN_LINES,
                6usize,
            ),
            (
                RD_INITIAL_COUNT_WAREHOUSES,
                SQL_INITIAL_COUNT_WAREHOUSES,
                3usize,
            ),
            (
                RD_INITIAL_COUNT_STOCK_PRODUCT,
                SQL_INITIAL_COUNT_STOCK_PRODUCT,
                2usize,
            ),
            (RD_PMS_PRODUCT_OPTIONS, SQL_PMS_PRODUCT_OPTIONS, 1usize),
            (RD_PMS_WAREHOUSE_ID, SQL_PMS_WAREHOUSE_ID, 3usize),
            (
                RD_PMS_PRODUCT_WAREHOUSE_SCOPE,
                SQL_PMS_PRODUCT_WAREHOUSE_SCOPE,
                4usize,
            ),
            (
                RD_ATTACHMENT_PRODUCT_IMAGE,
                SQL_ATTACHMENT_PRODUCT_IMAGE,
                2usize,
            ),
            (
                RD_EXEC_SALES_ORDERS_EVIDENCE,
                SQL_EXEC_SALES_ORDERS_EVIDENCE,
                16usize,
            ),
            (
                RD_EXEC_SALES_CANCELLATIONS_EVIDENCE,
                SQL_EXEC_SALES_CANCELLATIONS_EVIDENCE,
                15usize,
            ),
            (
                RD_EXEC_SALES_CANCELLATION_VALUE_EVIDENCE,
                SQL_EXEC_SALES_CANCELLATION_VALUE_EVIDENCE,
                16usize,
            ),
            (
                RD_EXEC_SALES_FULFILLMENT_EVIDENCE,
                SQL_EXEC_SALES_FULFILLMENT_EVIDENCE,
                15usize,
            ),
            (
                RD_POLICY_PURCHASE_RECEIPT,
                SQL_POLICY_PURCHASE_RECEIPT,
                2usize,
            ),
            (RD_POLICY_FULFILLMENT, SQL_POLICY_FULFILLMENT, 2usize),
            (RD_POLICY_PRODUCT, SQL_POLICY_PRODUCT, 2usize),
            (
                RD_POSTING_PREREQUISITE_STATE,
                SQL_POSTING_PREREQUISITE_STATE,
                5usize,
            ),
            (
                RD_INVENTORY_ATTACHMENT_WAREHOUSES,
                SQL_INVENTORY_ATTACHMENT_WAREHOUSES,
                2usize,
            ),
            (
                RD_INVENTORY_ATTACHMENT_PRODUCTS,
                SQL_INVENTORY_ATTACHMENT_PRODUCTS,
                2usize,
            ),
            (
                RD_INVENTORY_ATTACHMENT_STOCK,
                SQL_INVENTORY_ATTACHMENT_STOCK,
                3usize,
            ),
            (
                RD_INVENTORY_ATTACHMENT_RECEIPT,
                SQL_INVENTORY_ATTACHMENT_RECEIPT,
                2usize,
            ),
            (
                RD_WORKSPACE_ORDER_EXISTS,
                SQL_WORKSPACE_ORDER_EXISTS,
                1usize,
            ),
            (RD_ORDER_BY_SOURCE_ID, SQL_ORDER_BY_SOURCE_ID, 2usize),
            (RD_ORDER_LINE_BY_ORDER, SQL_ORDER_LINE_BY_ORDER, 2usize),
            (
                RD_FULFILLMENT_LINE_SOURCE,
                SQL_FULFILLMENT_LINE_SOURCE,
                2usize,
            ),
            (
                RD_RETURN_FULFILLMENT_LINE_TOTALS,
                SQL_RETURN_FULFILLMENT_LINE_TOTALS,
                1usize,
            ),
            (
                RD_RETURN_ALLOCATION_TOTALS,
                SQL_RETURN_ALLOCATION_TOTALS,
                1usize,
            ),
            (RD_RETURN_LINES_EVIDENCE, SQL_RETURN_LINES_EVIDENCE, 1usize),
            (RD_FULFILLMENT_BY_ORDER, SQL_FULFILLMENT_BY_ORDER, 1usize),
            (RD_ORDER_LINE_PRODUCT, SQL_ORDER_LINE_PRODUCT, 2usize),
            (
                RD_ORDER_LINE_FULFILLMENT_TOTALS,
                SQL_ORDER_LINE_FULFILLMENT_TOTALS,
                1usize,
            ),
            (RD_FULFILLMENT, SQL_FULFILLMENT, 2usize),
            (RD_FULFILLMENT_TOTALS, SQL_FULFILLMENT_TOTALS, 1usize),
            (RD_FULFILLMENT_ORDER_ID, SQL_FULFILLMENT_ORDER_ID, 2usize),
            (RD_PRODUCTION_PRODUCTS, SQL_PRODUCTION_PRODUCTS, 1usize),
            (
                RD_PRODUCTION_DEMAND_SOURCES,
                SQL_PRODUCTION_DEMAND_SOURCES,
                3usize,
            ),
            (
                RD_PRODUCTION_DEMAND_SOURCE,
                SQL_PRODUCTION_DEMAND_SOURCE,
                5usize,
            ),
            (
                RD_PRODUCTION_INCOMING_SUPPLY,
                SQL_PRODUCTION_INCOMING_SUPPLY,
                4usize,
            ),
            (
                RD_TRANSFER_ACTIVE_WAREHOUSES,
                SQL_TRANSFER_ACTIVE_WAREHOUSES,
                1usize,
            ),
            (RD_FLOW_SERVICE_ORDER, SQL_FLOW_SERVICE_ORDER, 2usize),
            (
                RD_FLOW_FULFILLMENT_PENDING,
                SQL_FLOW_FULFILLMENT_PENDING,
                2usize,
            ),
            (
                RD_ORDER_ATTACHMENT_PURCHASE,
                SQL_ORDER_ATTACHMENT_PURCHASE,
                2usize,
            ),
            (
                RD_ORDER_ATTACHMENT_QUOTE_SALES,
                SQL_ORDER_ATTACHMENT_QUOTE_SALES,
                2usize,
            ),
            (RD_POLICY_SALES_DELIVERY, SQL_POLICY_SALES_DELIVERY, 2usize),
            (RD_POLICY_PURCHASE_ORDER, SQL_POLICY_PURCHASE_ORDER, 2usize),
            (RD_FULFILLMENT_CURRENT, SQL_FULFILLMENT_CURRENT, 3usize),
            (RD_RETURN_STOCK_LINES, SQL_RETURN_STOCK_LINES, 1usize),
            (
                RD_RETURN_VERSION_BY_COMPANY,
                SQL_RETURN_VERSION_BY_COMPANY,
                2usize,
            ),
            (RD_ORDER_STATE_VERSION, SQL_ORDER_STATE_VERSION, 2usize),
            (RD_PRODUCT_SOURCE_IMAGE, SQL_PRODUCT_SOURCE_IMAGE, 2usize),
            (
                RD_PRODUCT_CREATE_RECEIPT,
                SQL_PRODUCT_CREATE_RECEIPT,
                4usize,
            ),
            (RD_SERVICE_PRODUCTS, SQL_SERVICE_PRODUCTS, 1usize),
            (
                RD_GUARD_FULFILLMENT_ORDER_VERSION,
                SQL_GUARD_FULFILLMENT_ORDER_VERSION,
                3usize,
            ),
            (
                RD_GUARD_ORDER_CONFIRMED_VERSION,
                SQL_GUARD_ORDER_CONFIRMED_VERSION,
                3usize,
            ),
            (
                RD_GUARD_SALES_SOURCE_ORDER,
                SQL_GUARD_SALES_SOURCE_ORDER,
                3usize,
            ),
            (
                RD_GUARD_RETURN_CREDIT_CAPACITY,
                SQL_GUARD_RETURN_CREDIT_CAPACITY,
                3usize,
            ),
            (RD_GUARD_RETURN_VERSION, SQL_GUARD_RETURN_VERSION, 3usize),
            (RD_POSTING_RECEIPT, SQL_POSTING_RECEIPT, 4usize),
            (
                RD_POSTING_RECEIPT_RECORD,
                SQL_POSTING_RECEIPT_RECORD,
                5usize,
            ),
            (
                RD_MFG_INITIALIZED_RECEIPT,
                SQL_MFG_INITIALIZED_RECEIPT,
                2usize,
            ),
            (RD_COMMAND_RECEIPT, SQL_COMMAND_RECEIPT, 3usize),
            (RD_FLOW_ASSIGN_RECEIPT, SQL_FLOW_ASSIGN_RECEIPT, 4usize),
            (RD_GUARD_POSTING_ABSENT, SQL_GUARD_POSTING_ABSENT, 1usize),
            (RD_POSTING_HISTORY_STATE, SQL_POSTING_HISTORY_STATE, 4usize),
            (
                RD_STOCK_BY_WAREHOUSE_PRODUCT,
                SQL_STOCK_BY_WAREHOUSE_PRODUCT,
                2usize,
            ),
            (
                RD_SERVICE_REFUND_CASH_ACCOUNTS,
                SQL_SERVICE_REFUND_CASH_ACCOUNTS,
                2usize,
            ),
            (RD_REFUND_CASH_ACCOUNTS, SQL_REFUND_CASH_ACCOUNTS, 4usize),
            (
                RD_SERVICE_REFUND_CASH_SOURCE,
                SQL_SERVICE_REFUND_CASH_SOURCE,
                3usize,
            ),
            (
                RD_GUARD_SERVICE_REFUND_CASH_SOURCE,
                SQL_GUARD_SERVICE_REFUND_CASH_SOURCE,
                4usize,
            ),
        ];
        for (kind, sql, bind_count) in expected {
            let statement = read_statement(kind).expect("registered owner read kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, bind_count);
            assert!(
                sql.starts_with("SELECT ")
                    || sql.starts_with("EXISTS(")
                    || sql.starts_with("NOT EXISTS(")
                    || sql.starts_with("(SELECT ")
                    || sql.starts_with("COALESCE("),
                "owner read must be SELECT-only or a SELECT guard: {sql}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "owner read must not mutate: {forbidden}"
                );
            }
            assert!(
                sql.contains("commerce_products")
                    || sql.contains("commerce_warehouses")
                    || sql.contains("commerce_settings")
                    || sql.contains("commerce_orders")
                    || sql.contains("commerce_fulfillments")
                    || sql.contains("commerce_fulfillment_lines")
                    || sql.contains("commerce_order_lines")
                    || sql.contains("commerce_returns")
                    || sql.contains("commerce_return_lines")
                    || sql.contains("commerce_return_lot_allocations")
                    || sql.contains("commerce_stock")
                    || sql.contains("inventory_active_reservations")
                    || sql.contains("commerce_mfg_existing_posting_confirmations")
                    || sql.contains("command_receipts")
                    || sql.contains("to_regclass("),
                "owner read must stay on owner-local Commerce tables or schema probes: {sql}"
            );
            assert_eq!(sql.matches('?').count(), bind_count);
        }
        assert_eq!(STATEMENTS.len(), 245);
    }

    #[test]
    fn command_plan_census_partitions_every_kind_exactly() {
        fn values(count: usize) -> Vec<serde_json::Value> {
            vec![serde_json::Value::String("x".into()); count]
        }
        let guards: Vec<_> = STATEMENTS
            .iter()
            .filter(|s| is_guard_kind(s.kind))
            .collect();
        let zero: Vec<_> = STATEMENTS.iter().filter(|s| s.bind_count == 0).collect();
        let exec: Vec<_> = STATEMENTS
            .iter()
            .filter(|s| {
                crate::adapters::native_commerce_read_exec::command_plan_executes(
                    s.kind,
                    &values(s.bind_count),
                )
            })
            .collect();
        assert_eq!(STATEMENTS.len(), 245);
        assert_eq!(guards.len(), 49);
        assert_eq!(guards.iter().filter(|s| s.bind_count > 0).count(), 49);
        assert_eq!(guards.iter().filter(|s| s.bind_count == 0).count(), 0);
        assert_eq!(zero.len(), 2);
        assert_eq!(exec.len(), 245);
        for statement in &guards {
            assert!(
                crate::adapters::native_commerce_read_exec::command_plan_executes(
                    statement.kind,
                    &values(statement.bind_count),
                ),
                "{}",
                statement.kind
            );
        }
        for statement in &zero {
            assert!(
                crate::adapters::native_commerce_read_exec::command_plan_executes(
                    statement.kind,
                    &values(statement.bind_count),
                ),
                "{}",
                statement.kind
            );
        }
        assert_eq!(SOURCE_FRAGMENTS.len(), 73);
        assert_eq!(
            SOURCE_FRAGMENTS
                .iter()
                .filter(|s| s.bind_count == 0)
                .count(),
            73
        );
        for statement in SOURCE_FRAGMENTS {
            assert!(
                !crate::adapters::native_commerce_read_exec::command_plan_executes(
                    statement.kind,
                    &values(statement.bind_count),
                ),
                "{}",
                statement.kind
            );
        }
        assert_eq!(WRITES.len(), 4);
        for write in WRITES {
            assert!(
                !crate::adapters::native_commerce_read_exec::command_plan_executes(
                    write.kind,
                    &values(write.bind_count),
                ),
                "{}",
                write.kind
            );
            assert!(
                crate::adapters::native_commerce_read_exec::resolve_read(
                    write.kind,
                    &values(write.bind_count),
                )
                .is_none(),
                "{}",
                write.kind
            );
        }
        assert!(is_guard_kind("commerce_rd_guard_order_state"));
        assert!(!is_guard_kind("commerce_rd_settings_by_company"));
        assert!(!is_guard_kind("commerce_write_attachment_order_version_step"));
    }

    /// The posting and flow replay receipts and the posting-absence guard keep
    /// their retired literals, bind order and owner operation predicates.
    #[test]
    fn posting_receipts_and_absence_keep_their_exact_literals() {
        for (kind, sql, binds) in [
            (RD_POSTING_RECEIPT, SQL_POSTING_RECEIPT, 4usize),
            (
                RD_POSTING_RECEIPT_RECORD,
                SQL_POSTING_RECEIPT_RECORD,
                5usize,
            ),
            (
                RD_MFG_INITIALIZED_RECEIPT,
                SQL_MFG_INITIALIZED_RECEIPT,
                2usize,
            ),
            (RD_COMMAND_RECEIPT, SQL_COMMAND_RECEIPT, 3usize),
            (RD_FLOW_ASSIGN_RECEIPT, SQL_FLOW_ASSIGN_RECEIPT, 4usize),
            (RD_GUARD_POSTING_ABSENT, SQL_GUARD_POSTING_ABSENT, 1usize),
            (RD_POSTING_HISTORY_STATE, SQL_POSTING_HISTORY_STATE, 4usize),
        ] {
            let plan = read_statement(kind).expect("posting receipt read");
            assert_eq!(plan.sql, sql, "{kind}");
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(sql.matches('?').count(), binds, "{kind}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains("FOR UPDATE"), "{kind}");
            assert!(!sql.contains("FOR SHARE"), "{kind}");
        }
        assert_eq!(
            SQL_POSTING_RECEIPT,
            "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"
        );
        assert_eq!(
            SQL_POSTING_RECEIPT_RECORD,
            "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"
        );
        assert_eq!(
            SQL_MFG_INITIALIZED_RECEIPT,
            "SELECT 1 FROM command_receipts WHERE operation='commerce.manufacturing-posting-setup.initialize' AND record_id=? AND authority_json::jsonb->>'companyId'=?"
        );
        assert_eq!(
            SQL_COMMAND_RECEIPT,
            "SELECT operation,record_id FROM command_receipts WHERE command_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"
        );
        assert_eq!(
            SQL_FLOW_ASSIGN_RECEIPT,
            "SELECT 1 FROM command_receipts WHERE command_id=? AND operation='flow.assign' AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"
        );
        assert_eq!(
            SQL_GUARD_POSTING_ABSENT,
            "NOT EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=?)"
        );
    }

    #[test]
    fn order_by_source_id_keeps_its_exact_literal() {
        let plan = read_statement(RD_ORDER_BY_SOURCE_ID).expect("source-id lookup");
        assert_eq!(
            plan.sql,
            "SELECT id,number FROM commerce_orders WHERE source_id=? AND company_id=?"
        );
        assert_eq!(plan.bind_count, 2);
        assert_eq!(plan.sql.matches('?').count(), 2);
        assert!(!plan.sql.contains(';'));
    }

    /// The workspace order-existence probe keeps its exact single-bind text.
    #[test]
    fn workspace_order_exists_keeps_its_exact_literal() {
        let plan = read_statement(RD_WORKSPACE_ORDER_EXISTS).expect("workspace order probe");
        assert_eq!(plan.sql, "SELECT 1 FROM commerce_orders WHERE id=?");
        assert_eq!(plan.bind_count, 1);
        assert_eq!(plan.sql.matches('?').count(), 1);
        assert!(!plan.sql.contains(';'));
    }

    /// Inventory attachment images keep their exact JSON projections and
    /// ordered company/id-list bind positions.
    #[test]
    fn inventory_attachment_images_keep_their_exact_literals() {
        for (kind, sql, binds) in [
            (
                RD_INVENTORY_ATTACHMENT_WAREHOUSES,
                SQL_INVENTORY_ATTACHMENT_WAREHOUSES,
                2,
            ),
            (
                RD_INVENTORY_ATTACHMENT_PRODUCTS,
                SQL_INVENTORY_ATTACHMENT_PRODUCTS,
                2,
            ),
            (
                RD_INVENTORY_ATTACHMENT_STOCK,
                SQL_INVENTORY_ATTACHMENT_STOCK,
                3,
            ),
            (
                RD_INVENTORY_ATTACHMENT_RECEIPT,
                SQL_INVENTORY_ATTACHMENT_RECEIPT,
                2,
            ),
        ] {
            let plan = read_statement(kind).expect("inventory attachment image");
            assert_eq!(plan.sql, sql, "{kind}");
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(sql.matches('?').count(), binds, "{kind}");
            assert!(sql.starts_with("SELECT jsonb_"), "{kind}");
            assert!(!sql.contains(';'), "{kind}");
        }
    }

    /// Posting-prerequisite state keeps all five owner-local predicates and
    /// their repeated company bind positions byte-for-byte.
    #[test]
    fn posting_prerequisite_state_keeps_its_exact_literal() {
        let plan = read_statement(RD_POSTING_PREREQUISITE_STATE).expect("posting state");
        assert_eq!(plan.sql, SQL_POSTING_PREREQUISITE_STATE);
        assert_eq!(plan.bind_count, 5);
        assert_eq!(plan.sql.matches('?').count(), 5);
        for table in [
            "commerce_settings",
            "commerce_orders",
            "commerce_stock_moves",
            "commerce_stock s",
            "commerce_goods_valuations",
        ] {
            assert!(plan.sql.contains(table), "{table}");
        }
        assert!(plan.sql.contains(" configured,"));
        assert!(plan.sql.ends_with(" history"));
        assert!(!plan.sql.contains(';'));
    }

    /// Attachment policy descriptors keep exact aliases, NULL projections
    /// and the two `[target_id, company_id]` bind positions.
    #[test]
    fn policy_descriptor_reads_keep_their_exact_literals() {
        for (kind, sql) in [
            (RD_POLICY_PURCHASE_RECEIPT, SQL_POLICY_PURCHASE_RECEIPT),
            (RD_POLICY_FULFILLMENT, SQL_POLICY_FULFILLMENT),
            (RD_POLICY_PRODUCT, SQL_POLICY_PRODUCT),
        ] {
            let plan = read_statement(kind).expect("policy descriptor read");
            assert_eq!(plan.sql, sql, "{kind}");
            assert_eq!(plan.bind_count, 2, "{kind}");
            assert_eq!(sql.matches('?').count(), 2, "{kind}");
            assert!(sql.starts_with("SELECT "), "{kind}");
            assert!(!sql.contains(';'), "{kind}");
        }
    }

    /// Executive evidence plans cover every live condition variant with
    /// NULL-safe optional selectors and fixed bind positions.
    #[test]
    fn executive_evidence_plans_cover_the_closed_metric_variants() {
        for (kind, binds, marker) in [
            (
                RD_EXEC_SALES_ORDERS_EVIDENCE,
                16,
                "o.state IN ('confirmed','partially_fulfilled','fulfilled') AND o.order_date BETWEEN ? AND ? AND o.currency=?",
            ),
            (
                RD_EXEC_SALES_CANCELLATIONS_EVIDENCE,
                15,
                "o.state='cancelled' AND o.updated_at>=? AND o.updated_at<?",
            ),
            (
                RD_EXEC_SALES_CANCELLATION_VALUE_EVIDENCE,
                16,
                "AND o.approved_by IS NOT NULL AND o.currency=?",
            ),
            (
                RD_EXEC_SALES_FULFILLMENT_EVIDENCE,
                15,
                "EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id)",
            ),
        ] {
            let plan = read_statement(kind).expect("executive evidence plan");
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), binds, "{kind}");
            assert!(plan.sql.contains(marker), "{kind}");
            assert_eq!(plan.sql.matches("?::text IS NULL OR").count(), 5, "{kind}");
            assert!(plan.sql.starts_with("SELECT "), "{kind}");
            assert!(!plan.sql.contains(';'), "{kind}");
        }
    }

    /// The Service refund projection and its three closed wrappers keep the
    /// exact bytes of the retired TypeScript relation.
    #[test]
    fn service_refund_rowsets_keep_their_exact_bytes() {
        assert_eq!(
            format!(
                "{:x}",
                Sha256::digest(SQL_SERVICE_REFUND_CASH_SOURCES.as_bytes())
            ),
            "4696a387f82689d6da38e8f7d14fed2be1cad21e9ab6a37f6c320edc81911c06"
        );
        for (kind, sql, digest) in [
            (
                RD_SERVICE_REFUND_CASH_ACCOUNTS,
                SQL_SERVICE_REFUND_CASH_ACCOUNTS,
                "46c88cbeaf0c641ad48c7a81f6cad26d092836d0279cfaa83da8014edccc1307",
            ),
            (
                RD_SERVICE_REFUND_CASH_SOURCE,
                SQL_SERVICE_REFUND_CASH_SOURCE,
                "9ecbd283f4fdf44da2b335aedfc6fae41efea573056da2622a9f21a68dbc0aa8",
            ),
            (
                RD_GUARD_SERVICE_REFUND_CASH_SOURCE,
                SQL_GUARD_SERVICE_REFUND_CASH_SOURCE,
                "53f1aeac0effbc4ad58cf05f199ad1f10fef8a3f471bff8fdbe0e49cb39e81e8",
            ),
        ] {
            assert_eq!(
                sql,
                read_statement(kind).expect("service refund rowset").sql
            );
            assert_eq!(
                format!("{:x}", Sha256::digest(sql.as_bytes())),
                digest,
                "{kind}"
            );
        }
        assert_eq!(
            SQL_SERVICE_REFUND_CASH_SOURCES
                .matches("SELECT refund.id obligation_id")
                .count(),
            1
        );
    }

    /// Follow-up closed-renderer and fixed-rowset batch keeps exact binds.
    #[test]
    fn followup_closed_renderers_keep_exact_binds() {
        let expected = [
            (RD_RECORD_SOURCE_ORDER, SQL_RECORD_SOURCE_ORDER, 9usize),
            (
                RD_GUARD_RECORD_SOURCE_ORDER,
                SQL_GUARD_RECORD_SOURCE_ORDER,
                10usize,
            ),
            (RD_MASTER_PRODUCT_SOURCE, SQL_MASTER_PRODUCT_SOURCE, 2usize),
            (
                RD_MASTER_WAREHOUSE_SOURCE,
                SQL_MASTER_WAREHOUSE_SOURCE,
                4usize,
            ),
            (RD_WORK_REFERENCE_ORDERS, SQL_WORK_REFERENCE_ORDERS, 1usize),
            (
                RD_GUARD_MFG_INVENTORY_MAPPING,
                SQL_GUARD_MFG_INVENTORY_MAPPING,
                3usize,
            ),
            (
                RD_GUARD_MFG_FUNCTIONAL_CURRENCY,
                SQL_GUARD_MFG_FUNCTIONAL_CURRENCY,
                3usize,
            ),
            (
                RD_INVOICE_GOODS_CARRYING,
                SQL_INVOICE_GOODS_CARRYING,
                2usize,
            ),
            (
                RD_GUARD_INVOICE_GOODS_CARRYING,
                SQL_GUARD_INVOICE_GOODS_CARRYING,
                11usize,
            ),
            (
                RD_WORK_FULFILLMENTS_ROWS,
                SQL_WORK_FULFILLMENTS_ROWS,
                1usize,
            ),
            (RD_QUALITY_ORIGIN_ROW, SQL_QUALITY_ORIGIN_ROW, 10usize),
            (RD_LANDED_COST_RECEIPT, SQL_LANDED_COST_RECEIPT, 4usize),
            (
                RD_SUPPLIER_BILL_MATCH_RECEIPT_IDS,
                SQL_SUPPLIER_BILL_RECEIPT_IDS,
                1usize,
            ),
            (
                RD_SUPPLIER_BILL_MATCH_RECEIPT_IDS_ACTIVE,
                SQL_SUPPLIER_BILL_RECEIPT_IDS_ACTIVE,
                1usize,
            ),
            (RD_INITIAL_STOCK_SOURCE, SQL_INITIAL_STOCK_SOURCE, 1usize),
            (
                RD_MFG_INITIAL_STOCK_SOURCE,
                SQL_MFG_INITIAL_STOCK_SOURCE,
                1usize,
            ),
            (
                RD_SERVICE_INITIAL_STOCK_SOURCE,
                SQL_SERVICE_INITIAL_STOCK_SOURCE,
                1usize,
            ),
            (
                RD_POS_INITIAL_STOCK_SOURCE,
                SQL_POS_INITIAL_STOCK_SOURCE,
                3usize,
            ),
            (RD_GUARD_ORDER_STATE, SQL_GUARD_ORDER_STATE, 3usize),
            (RD_GUARD_ORDER_STATES, SQL_GUARD_ORDER_STATES, 4usize),
            (
                RD_PURCHASE_REQUEST_ORDER_ROWS,
                SQL_PURCHASE_REQUEST_ORDER_ROWS,
                5usize,
            ),
            (
                RD_GUARD_PURCHASE_ORDER_VERSION,
                SQL_GUARD_PURCHASE_ORDER_VERSION,
                6usize,
            ),
            (
                RD_GUARD_RETURN_INVOICE_UNREJECTED,
                SQL_GUARD_RETURN_INVOICE_UNREJECTED,
                1usize,
            ),
            (
                RD_GUARD_RETURN_PENDING_APPROVED,
                SQL_GUARD_RETURN_PENDING_APPROVED,
                2usize,
            ),
            (
                RD_RETURN_CREDIT_ACCOUNT_TOTALS,
                SQL_RETURN_CREDIT_ACCOUNT_TOTALS,
                2usize,
            ),
            (RD_BILLING_TEST_ENTRY, SQL_BILLING_TEST_ENTRY, 1usize),
            (
                RD_BILLING_TEST_SOURCE_KEY,
                SQL_BILLING_TEST_SOURCE_KEY,
                1usize,
            ),
            (RD_BILLING_TEST_TOTALS, SQL_BILLING_TEST_TOTALS, 1usize),
            (RD_BILLING_TEST_BALANCE, SQL_BILLING_TEST_BALANCE, 1usize),
            (RD_POLICY_COMMERCE_ORDER, SQL_POLICY_COMMERCE_ORDER, 2usize),
            (
                RD_POLICY_COMMERCE_ORDER_DELIVERY,
                SQL_POLICY_COMMERCE_ORDER_DELIVERY,
                2usize,
            ),
            (
                RD_POLICY_COMMERCE_RETURN,
                SQL_POLICY_COMMERCE_RETURN,
                2usize,
            ),
            (
                RD_POLICY_PURCHASE_ORDER_DESCRIPTOR,
                SQL_POLICY_PURCHASE_ORDER_DESCRIPTOR,
                2usize,
            ),
            (
                RD_ATTACHMENT_WITNESS_ORDER,
                SQL_ATTACHMENT_WITNESS_ORDER,
                2usize,
            ),
            (
                RD_ATTACHMENT_WITNESS_FULFILLMENT,
                SQL_ATTACHMENT_WITNESS_FULFILLMENT,
                2usize,
            ),
            (
                RD_ATTACHMENT_WITNESS_RETURN,
                SQL_ATTACHMENT_WITNESS_RETURN,
                2usize,
            ),
            (
                RD_GUARD_ATTACHMENT_SOURCE_ORDER,
                SQL_GUARD_ATTACHMENT_SOURCE_ORDER,
                7usize,
            ),
            (
                RD_GUARD_ATTACHMENT_SOURCE_FULFILLMENT,
                SQL_GUARD_ATTACHMENT_SOURCE_FULFILLMENT,
                7usize,
            ),
            (
                RD_GUARD_ATTACHMENT_SOURCE_RETURN,
                SQL_GUARD_ATTACHMENT_SOURCE_RETURN,
                7usize,
            ),
            (RD_STOCK_AVAILABLE_ROWS, SQL_STOCK_AVAILABLE_ROWS, 2usize),
            (RD_STOCK_SERVICE_ROW, SQL_STOCK_SERVICE_ROW, 4usize),
            (RD_GUARD_STOCK_AVAILABLE, SQL_GUARD_STOCK_AVAILABLE, 4usize),
            (RD_COUNT_STOCK_OPTIONS, SQL_COUNT_STOCK_OPTIONS, 3usize),
            (
                RD_TRANSFER_STOCK_AVAILABLE,
                SQL_TRANSFER_STOCK_AVAILABLE,
                3usize,
            ),
            (RD_TRANSFER_STOCK_SOURCE, SQL_TRANSFER_STOCK_SOURCE, 3usize),
            (
                RD_GUARD_TRANSFER_STOCK_SNAPSHOT,
                SQL_GUARD_TRANSFER_STOCK_SNAPSHOT,
                5usize,
            ),
            (
                RD_PRODUCTION_STOCK_AVAILABLE,
                SQL_PRODUCTION_STOCK_AVAILABLE,
                2usize,
            ),
        ];
        for (kind, sql, bind_count) in expected {
            let statement = read_statement(kind).expect("registered follow-up read kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, bind_count);
            assert_eq!(sql.matches('?').count(), bind_count);
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains("FOR UPDATE"), "{kind}");
            assert!(!sql.contains("FOR SHARE"), "{kind}");
        }
        for sql in [
            SQL_RETURN_FULFILLMENT_LINE_TOTALS,
            SQL_RETURN_ALLOCATION_TOTALS,
            SQL_ORDER_LINE_FULFILLMENT_TOTALS,
            SQL_FULFILLMENT_TOTALS,
            SQL_RETURN_CREDIT_ACCOUNT_TOTALS,
            SQL_STOCK_AVAILABLE_ROWS,
            SQL_TRANSFER_STOCK_AVAILABLE,
            SQL_TRANSFER_STOCK_SOURCE,
            SQL_PRODUCTION_STOCK_AVAILABLE,
        ] {
            assert_eq!(
                sql.matches("SUM(").count(),
                sql.matches("::bigint").count()
            );
        }
    }

    /// The attachment product image keeps its exact alias, projection and
    /// `[product_id, company_id]` bind order.
    #[test]
    fn attachment_product_image_keeps_its_exact_literal() {
        let plan = read_statement(RD_ATTACHMENT_PRODUCT_IMAGE).expect("product image");
        assert_eq!(
            plan.sql,
            "SELECT to_jsonb(p)::text image FROM commerce_products p WHERE p.id=? AND p.company_id=?"
        );
        assert_eq!(plan.bind_count, 2);
        assert_eq!(plan.sql.matches('?').count(), 2);
        assert!(plan.sql.starts_with("SELECT "));
        assert!(!plan.sql.contains(';'));
    }

    /// PMS owner-local reads keep their exact aliases, predicates and bind
    /// positions; the FOR UPDATE stock read stays outside this registry.
    #[test]
    fn pms_owner_local_reads_keep_their_exact_literals() {
        let products = read_statement(RD_PMS_PRODUCT_OPTIONS).expect("product options");
        let warehouse = read_statement(RD_PMS_WAREHOUSE_ID).expect("warehouse id");
        let scope = read_statement(RD_PMS_PRODUCT_WAREHOUSE_SCOPE).expect("scope witness");
        assert_eq!(
            products.sql,
            "SELECT id,name FROM commerce_products WHERE company_id=? AND status='active'"
        );
        assert_eq!(
            warehouse.sql,
            "SELECT id FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND status='active'"
        );
        assert_eq!(
            scope.sql,
            "SELECT 1 FROM commerce_products p JOIN commerce_warehouses w ON w.id=? WHERE p.id=? AND p.company_id=? AND w.company_id=p.company_id AND w.branch_id=? AND p.status='active' AND w.status='active'"
        );
        for (statement, binds) in [(products, 1), (warehouse, 3), (scope, 4)] {
            assert_eq!(statement.bind_count, binds);
            assert_eq!(statement.sql.matches('?').count(), binds);
            assert!(statement.sql.starts_with("SELECT "));
            assert!(!statement.sql.contains(';'));
            assert!(!statement.sql.contains("FOR UPDATE"));
        }
    }

    /// Initial-count master reads keep their exact ordering and owner-local
    /// predicates with the same bind positions.
    #[test]
    fn initial_count_master_reads_keep_their_exact_literals() {
        let warehouses = read_statement(RD_INITIAL_COUNT_WAREHOUSES).expect("warehouse choices");
        let product = read_statement(RD_INITIAL_COUNT_STOCK_PRODUCT).expect("stock product");
        assert_eq!(
            warehouses.sql,
            "SELECT id,name,branch_id FROM commerce_warehouses WHERE company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?) ORDER BY name,id"
        );
        assert_eq!(
            product.sql,
            "SELECT * FROM commerce_products WHERE id=? AND company_id=? AND status='active' AND item_type='stock'"
        );
        assert_eq!(warehouses.bind_count, 3);
        assert_eq!(
            warehouses
                .sql
                .matches("?::text IS NULL OR branch_id=?")
                .count(),
            1
        );
        assert_eq!(product.bind_count, 2);
        for statement in [warehouses, product] {
            assert_eq!(statement.sql.matches('?').count(), statement.bind_count);
            assert!(statement.sql.starts_with("SELECT "));
            assert!(!statement.sql.contains(';'));
        }
    }

    /// Purchase-control reads keep their exact target predicates and the
    /// return-line witness with six ordered branch/department binds.
    #[test]
    fn purchase_control_reads_keep_their_exact_literals() {
        let order = read_statement(RD_PURCHASE_CONTROL_ORDER).expect("order target");
        let invoice = read_statement(RD_PURCHASE_CONTROL_INVOICE).expect("invoice target");
        let returns = read_statement(RD_PURCHASE_CONTROL_RETURN_LINES).expect("return lines");
        assert_eq!(
            order.sql,
            "SELECT DISTINCT o.id,o.kind,o.company_id,o.branch_id,o.department_id FROM commerce_orders o WHERE o.id=?"
        );
        assert_eq!(
            invoice.sql,
            "SELECT DISTINCT o.id,o.kind,o.company_id,o.branch_id,o.department_id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id WHERE f.invoice_id=?"
        );
        assert!(
            returns
                .sql
                .starts_with("SELECT r.id,EXISTS(SELECT 1 FROM commerce_return_lines")
        );
        assert_eq!(returns.sql.matches("? IS NULL OR o.branch_id=?").count(), 1);
        assert_eq!(
            returns
                .sql
                .matches("? IS NULL OR o.department_id=?")
                .count(),
            1
        );
        assert_eq!(order.bind_count, 1);
        assert_eq!(invoice.bind_count, 1);
        assert_eq!(returns.bind_count, 6);
        assert_eq!(returns.sql.matches('?').count(), 6);
        for statement in [order, invoice, returns] {
            assert!(statement.sql.starts_with("SELECT "));
            assert!(!statement.sql.contains(';'));
            assert!(!statement.sql.contains("FOR UPDATE"));
        }
    }

    /// Sales notification lines keep the exact owner-local join, projection
    /// and single fulfillment bind.
    #[test]
    fn sales_notification_lines_keep_their_exact_literal() {
        let plan = read_statement(RD_SALES_NOTIFICATION_LINES).expect("notification lines");
        assert_eq!(
            plan.sql,
            "SELECT p.sku,fl.quantity_milli,p.unit FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id JOIN commerce_products p ON p.id=ol.product_id WHERE fl.fulfillment_id=? ORDER BY ol.ordinal"
        );
        assert_eq!(plan.bind_count, 1);
        assert_eq!(plan.sql.matches('?').count(), 1);
        assert!(plan.sql.starts_with("SELECT "));
        assert!(!plan.sql.contains(';'));
    }

    /// The existing-posting confirmation image keeps its byte-exact owner
    /// projection and single company bind.
    #[test]
    fn mfg_posting_confirmation_image_keeps_its_exact_literal() {
        let plan = read_statement(RD_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE)
            .expect("mfg confirmation image");
        assert_eq!(
            plan.sql,
            "SELECT to_jsonb(s)::text image FROM commerce_mfg_existing_posting_confirmations s WHERE company_id=?"
        );
        assert_eq!(plan.bind_count, 1);
        assert_eq!(plan.sql.matches('?').count(), 1);
        assert!(plan.sql.starts_with("SELECT "));
        assert!(!plan.sql.contains(';'));
    }

    /// The POS full active-warehouses read keeps its two distinct branch bind
    /// positions and byte-exact `SELECT *` projection.
    #[test]
    fn pos_warehouses_all_keeps_its_exact_literal() {
        let plan = read_statement(RD_POS_WAREHOUSES_ALL).expect("pos warehouses");
        assert_eq!(
            plan.sql,
            "SELECT * FROM commerce_warehouses WHERE company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?) ORDER BY name"
        );
        assert_eq!(plan.bind_count, 3);
        assert_eq!(plan.sql.matches('?').count(), 3);
        assert_eq!(
            plan.sql.matches("?::text IS NULL OR branch_id=?").count(),
            1
        );
        assert!(!plan.sql.contains(';'));
    }

    /// The POS active-product count keeps its distinct-count projection,
    /// three closed POS projection joins and two branch bind positions
    /// byte-exact.
    #[test]
    fn pos_active_product_count_keeps_its_exact_literal() {
        let plan = read_statement(RD_POS_ACTIVE_PRODUCT_COUNT).expect("pos active product count");
        assert_eq!(plan.sql, SQL_POS_ACTIVE_PRODUCT_COUNT);
        assert_eq!(plan.bind_count, 3);
        assert_eq!(plan.sql.matches('?').count(), 3);
        assert_eq!(
            plan.sql.matches("?::text IS NULL OR r.branch_id=?").count(),
            1
        );
        assert!(
            plan.sql.starts_with(
                "SELECT COUNT(DISTINCT p.id)::int count FROM commerce_products p JOIN ("
            )
        );
        assert!(!plan.sql.contains(';'));
    }

    #[test]
    fn pos_warehouse_by_id_active_keeps_its_exact_literal() {
        let plan = read_statement(RD_POS_WAREHOUSE_BY_ID_ACTIVE).expect("pos warehouse point");
        assert_eq!(
            plan.sql,
            "SELECT * FROM commerce_warehouses WHERE id=? AND status='active' AND company_id=?"
        );
        assert_eq!(plan.bind_count, 2);
        assert_eq!(plan.sql.matches('?').count(), 2);
        assert!(!plan.sql.contains(';'));
    }

    /// The Commerce pages orders list keeps its fourteen binds in scope,
    /// kind, search, state and date order and the bare party join.
    #[test]
    fn orders_page_rows_keeps_its_exact_literal() {
        let plan = read_statement(RD_ORDERS_PAGE_ROWS).expect("orders page rows");
        assert_eq!(
            plan.sql,
            "SELECT o.*,p.name party_name,o.created_at::text page_key FROM commerce_orders o JOIN finance_parties p ON p.id=o.party_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind=? AND (?='' OR strpos(lower(o.number||' '||p.name||' '||o.state),lower(?))>0) AND (?='' OR o.state=?) AND (?='' OR o.order_date>=?) AND (?='' OR o.order_date<=?)"
        );
        assert_eq!(plan.bind_count, 14);
        assert_eq!(plan.sql.matches('?').count(), 14);
        assert!(!plan.sql.contains(';'));
    }

    /// Transit guard predicates keep their byte-exact EXISTS text and three
    /// bind positions for the workflow assertion.
    #[test]
    fn transit_guard_predicates_keep_their_exact_literals() {
        let location = read_statement(RD_TRANSIT_ACTIVE_LOCATION).expect("location guard");
        let version = read_statement(RD_TRANSIT_PRODUCT_VERSION).expect("version guard");
        assert_eq!(
            location.sql,
            "EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND status='active')"
        );
        assert_eq!(
            version.sql,
            "EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND status='active' AND version=?)"
        );
        for statement in [location, version] {
            assert_eq!(statement.bind_count, 3);
            assert_eq!(statement.sql.matches('?').count(), 3);
            assert!(statement.sql.starts_with("EXISTS(SELECT 1 FROM commerce_"));
            assert!(!statement.sql.contains(';'));
            assert!(!statement.sql.contains("FOR UPDATE"));
        }
    }

    /// Landed-cost reads keep their exact owner-local join, projection and
    /// single bind positions.
    #[test]
    fn landed_cost_reads_keep_their_exact_literals() {
        let lines = read_statement(RD_LANDED_COST_RECEIPT_LINES).expect("receipt lines");
        let config = read_statement(RD_LANDED_COST_POSTING_CONFIG).expect("posting config");
        assert_eq!(
            lines.sql,
            "SELECT fl.*,ol.product_id,p.tracking_mode FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id JOIN commerce_products p ON p.id=ol.product_id WHERE fl.fulfillment_id=? ORDER BY ol.ordinal"
        );
        assert_eq!(
            config.sql,
            "SELECT chart_id,inventory_account_id FROM commerce_settings WHERE company_id=?"
        );
        for statement in [lines, config] {
            assert_eq!(statement.bind_count, 1);
            assert_eq!(statement.sql.matches('?').count(), 1);
            assert!(statement.sql.starts_with("SELECT "));
            assert!(!statement.sql.contains(';'));
        }
    }

    /// POS private-image product reads keep their exact alias, projection and
    /// `[product_id, company_id]` bind order.
    #[test]
    fn pos_image_product_reads_keep_their_exact_literals() {
        let version = read_statement(RD_POS_PRODUCT_VERSION).expect("product version");
        let image = read_statement(RD_POS_PRODUCT_IMAGE).expect("product image");
        assert_eq!(
            version.sql,
            "SELECT version FROM commerce_products WHERE id=? AND company_id=?"
        );
        assert_eq!(
            image.sql,
            "SELECT to_jsonb(product)::text image FROM commerce_products product WHERE product.id=? AND product.company_id=?"
        );
        for statement in [version, image] {
            assert_eq!(statement.bind_count, 2);
            assert_eq!(statement.sql.matches('?').count(), 2);
            assert!(statement.sql.starts_with("SELECT "));
            assert!(!statement.sql.contains(';'));
        }
    }

    #[test]
    fn supplier_bill_receipt_ids_have_no_http_plan() {
        assert!(read_statement("commerce_rd_supplier_bill_receipt_ids").is_none());
        assert_eq!(
            SUPPLIER_BILL_RECEIPT_IDS_SQL,
            "SELECT f.id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id AND o.company_id=$1 AND o.kind='purchase' WHERE f.invoice_id=$2 ORDER BY f.id"
        );
    }

    /// The expense-posting prerequisite settings source keeps its byte-exact
    /// aliased image projection and single company bind.
    #[test]
    fn expense_prerequisite_settings_source_keeps_its_exact_literal() {
        let plan = read_statement(RD_EXPENSE_PREREQUISITE_SETTINGS_SOURCE)
            .expect("expense prerequisite source");
        assert_eq!(
            plan.sql,
            "SELECT to_jsonb(s)::text source FROM commerce_settings s WHERE s.company_id=?"
        );
        assert_eq!(plan.bind_count, 1);
        assert_eq!(plan.sql.matches('?').count(), 1);
        assert!(plan.sql.starts_with("SELECT "));
        assert!(!plan.sql.contains(';'));
    }

    /// Legacy attachment scope byte parity: the single closed descriptor keeps
    /// both alias expressions and the one id bind exactly as retired.
    #[test]
    fn legacy_attachment_scope_keeps_its_exact_literal() {
        let plan = read_statement(RD_LEGACY_ATTACHMENT_SCOPE).expect("legacy scope");
        assert_eq!(
            plan.sql,
            "SELECT company_id,branch_id branch_id,department_id department_id,version FROM commerce_orders WHERE id=?"
        );
        assert_eq!(plan.bind_count, 1);
        assert_eq!(plan.sql.matches('?').count(), 1);
        assert!(plan.sql.starts_with("SELECT "));
        assert!(!plan.sql.contains(';'));
    }

    /// r15 byte parity: both schema probes are fixed owner-table literals with
    /// no binds; the TS renderer that built them is deleted by this cutover.
    #[test]
    fn schema_ready_probes_keep_their_exact_literals() {
        let billing = read_statement(RD_BILLING_TEST_FINANCE_SCHEMA).expect("billing probe");
        let mfg = read_statement(RD_MFG_EXISTING_POSTING_SCHEMA).expect("mfg probe");
        assert_eq!(
            billing.sql,
            "SELECT to_regclass('billing_test_finance_documents') IS NOT NULL ready"
        );
        assert_eq!(
            mfg.sql,
            "SELECT to_regclass('commerce_mfg_existing_posting_confirmations') IS NOT NULL ready"
        );
        for statement in [billing, mfg] {
            assert_eq!(statement.bind_count, 0);
            assert_eq!(statement.sql.matches('?').count(), 0);
            assert!(statement.sql.starts_with("SELECT "));
            assert!(!statement.sql.contains(';'));
        }
    }

    /// r25 byte parity: these are composite-query source fragments rather than
    /// standalone scoped reads, so they carry no binds. Ownership of the exact
    /// literal lives here; the TS renderer (`read-tail-r25-dedupe-sql.ts`) is
    /// retired and cross-owner composites embed this text from Rust.
    #[test]
    fn settlement_line_source_fragments_keep_their_exact_literals() {
        let head = "SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE ";
        let sales = source_fragment(RD_SALES_SETTLEMENT_LINES).expect("sales fragment");
        let supply = source_fragment(RD_SUPPLY_SETTLEMENT_LINES).expect("supply fragment");
        assert_eq!(sales.sql, format!("{head}parent.kind IN ('quote','sales')"));
        assert_eq!(supply.sql, format!("{head}parent.kind='purchase'"));
        for statement in [sales, supply] {
            assert_eq!(statement.bind_count, 0);
            assert_eq!(statement.sql.matches('?').count(), 0);
            assert!(statement.sql.starts_with("SELECT "));
            assert!(!statement.sql.contains(';'));
            assert!(!statement.sql.contains("FOR UPDATE"));
            // Route-exposed validated fragment channel: resolvable with the
            // exact zero bind count, SQL byte-identical to the fragment.
            let routed = read_statement(statement.kind).expect("fragment route");
            assert_eq!(routed.sql, statement.sql);
            assert_eq!(routed.bind_count, 0);
        }
        assert_eq!(SOURCE_FRAGMENTS.len(), 73);
        assert!(source_fragment("commerce_rd_unknown").is_none());
    }

    /// Sales-package fragments keep the retired sync-map literals byte-for-byte.
    #[test]
    fn sales_package_source_fragments_keep_their_exact_literals() {
        for (kind, sql) in [
            (RD_SALES_PACKAGE_ORDERS, SQL_SALES_PACKAGE_ORDERS),
            (RD_SALES_PACKAGE_DELIVERIES, SQL_SALES_PACKAGE_DELIVERIES),
            (
                RD_SALES_PACKAGE_DELIVERY_LINES,
                SQL_SALES_PACKAGE_DELIVERY_LINES,
            ),
            (RD_SALES_PACKAGE_RETURNS, SQL_SALES_PACKAGE_RETURNS),
            (
                RD_SALES_PACKAGE_RETURN_LINES,
                SQL_SALES_PACKAGE_RETURN_LINES,
            ),
            (RD_SALES_PACKAGE_RETURN_LOTS, SQL_SALES_PACKAGE_RETURN_LOTS),
            (
                RD_SALES_PACKAGE_GOODS_VALUATIONS,
                SQL_SALES_PACKAGE_GOODS_VALUATIONS,
            ),
            (
                RD_SALES_PACKAGE_INVOICE_CARRYING,
                SQL_SALES_PACKAGE_INVOICE_CARRYING,
            ),
            (RD_SALES_PACKAGE_WAREHOUSES, SQL_SALES_PACKAGE_WAREHOUSES),
            (RD_SALES_PACKAGE_PRODUCTS, SQL_SALES_PACKAGE_PRODUCTS),
            (RD_SALES_PACKAGE_STOCK, SQL_SALES_PACKAGE_STOCK),
            (RD_SALES_PACKAGE_STOCK_MOVES, SQL_SALES_PACKAGE_STOCK_MOVES),
            (
                RD_SALES_PACKAGE_RETURN_STOCK_MOVES,
                SQL_SALES_PACKAGE_RETURN_STOCK_MOVES,
            ),
        ] {
            let fragment = source_fragment(kind).expect("sales package fragment");
            assert_eq!(fragment.sql, sql, "{kind}");
            assert_eq!(fragment.bind_count, 0, "{kind}");
            assert!(sql.starts_with("SELECT "), "{kind}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains('?'), "{kind}");
            let routed = read_statement(kind).expect("fragment route");
            assert_eq!(routed.sql, sql, "{kind}");
            assert_eq!(routed.bind_count, 0, "{kind}");
        }
        assert_eq!(
            SQL_SALES_PACKAGE_ORDERS,
            "SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')"
        );
        assert_eq!(
            SQL_SALES_PACKAGE_WAREHOUSES,
            "SELECT id,company_id,branch_id,status FROM commerce_warehouses"
        );
    }

    /// Supply-package fragments keep the retired sync-map literals byte-for-byte.
    #[test]
    fn supply_package_source_fragments_keep_their_exact_literals() {
        for (kind, sql) in [
            (RD_SUPPLY_PACKAGE_ORDERS, SQL_SUPPLY_PACKAGE_ORDERS),
            (
                RD_SUPPLY_PACKAGE_GOODS_VALUATIONS,
                SQL_SUPPLY_PACKAGE_GOODS_VALUATIONS,
            ),
            (
                RD_SUPPLY_PACKAGE_INVOICE_CARRYING,
                SQL_SUPPLY_PACKAGE_INVOICE_CARRYING,
            ),
            (RD_SUPPLY_PACKAGE_RECEIPTS, SQL_SUPPLY_PACKAGE_RECEIPTS),
            (
                RD_SUPPLY_PACKAGE_RECEIPT_LINES,
                SQL_SUPPLY_PACKAGE_RECEIPT_LINES,
            ),
            (RD_SUPPLY_PACKAGE_RETURNS, SQL_SUPPLY_PACKAGE_RETURNS),
            (
                RD_SUPPLY_PACKAGE_RETURN_LINES,
                SQL_SUPPLY_PACKAGE_RETURN_LINES,
            ),
            (RD_SUPPLY_PACKAGE_WAREHOUSES, SQL_SUPPLY_PACKAGE_WAREHOUSES),
            (RD_SUPPLY_PACKAGE_PRODUCTS, SQL_SUPPLY_PACKAGE_PRODUCTS),
        ] {
            let fragment = source_fragment(kind).expect("supply package fragment");
            assert_eq!(fragment.sql, sql, "{kind}");
            assert_eq!(fragment.bind_count, 0, "{kind}");
            assert!(sql.starts_with("SELECT "), "{kind}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains('?'), "{kind}");
            let routed = read_statement(kind).expect("fragment route");
            assert_eq!(routed.sql, sql, "{kind}");
            assert_eq!(routed.bind_count, 0, "{kind}");
        }
        assert_eq!(
            SQL_SUPPLY_PACKAGE_ORDERS,
            "SELECT * FROM commerce_orders WHERE kind='purchase'"
        );
        assert_eq!(
            SQL_SUPPLY_PACKAGE_PRODUCTS,
            "SELECT id,company_id,status,item_type,tracking_mode FROM commerce_products"
        );
        assert_eq!(
            SQL_SUPPLY_PACKAGE_WAREHOUSES,
            "SELECT id,company_id,branch_id,status FROM commerce_warehouses"
        );
    }

    /// Ecommerce-restricted settlement fragments keep the retired TS
    /// composition (`COMMERCE_SETTLEMENT_BY_ORDER_SQL` over the Sales
    /// package fragments, restricted to the ecommerce cart roots)
    /// byte-for-byte; zero-bind validated fragment channel.
    #[test]
    fn ecommerce_settlement_source_fragments_keep_their_exact_literals() {
        for (kind, sql) in [
            (
                RD_ECOMMERCE_SETTLEMENT_ORDERS,
                SQL_ECOMMERCE_SETTLEMENT_ORDERS,
            ),
            (
                RD_ECOMMERCE_SETTLEMENT_DELIVERIES,
                SQL_ECOMMERCE_SETTLEMENT_DELIVERIES,
            ),
            (
                RD_ECOMMERCE_SETTLEMENT_DELIVERY_LINES,
                SQL_ECOMMERCE_SETTLEMENT_DELIVERY_LINES,
            ),
            (
                RD_ECOMMERCE_SETTLEMENT_RETURNS,
                SQL_ECOMMERCE_SETTLEMENT_RETURNS,
            ),
            (
                RD_ECOMMERCE_SETTLEMENT_RETURN_LINES,
                SQL_ECOMMERCE_SETTLEMENT_RETURN_LINES,
            ),
            (
                RD_ECOMMERCE_SETTLEMENT_RETURN_LOTS,
                SQL_ECOMMERCE_SETTLEMENT_RETURN_LOTS,
            ),
            (
                RD_ECOMMERCE_SETTLEMENT_GOODS_VALUATIONS,
                SQL_ECOMMERCE_SETTLEMENT_GOODS_VALUATIONS,
            ),
            (
                RD_ECOMMERCE_SETTLEMENT_INVOICE_CARRYING,
                SQL_ECOMMERCE_SETTLEMENT_INVOICE_CARRYING,
            ),
        ] {
            let fragment = source_fragment(kind).expect("ecommerce settlement fragment");
            assert_eq!(fragment.sql, sql, "{kind}");
            assert_eq!(fragment.bind_count, 0, "{kind}");
            assert!(sql.starts_with("SELECT native.* FROM ("), "{kind}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains('?'), "{kind}");
            let routed = read_statement(kind).expect("fragment route");
            assert_eq!(routed.sql, sql, "{kind}");
            assert_eq!(routed.bind_count, 0, "{kind}");
        }
        assert_eq!(SOURCE_FRAGMENTS.len(), 73);
        assert!(SQL_ECOMMERCE_SETTLEMENT_ORDERS.contains("native.id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)"));
        assert!(SQL_ECOMMERCE_SETTLEMENT_RETURN_LOTS.contains("SELECT id FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') line WHERE line.return_id IN (SELECT id FROM (SELECT native.* FROM"));
    }

    /// Finance-record source fragments keep the retired TypeScript renders
    /// byte-for-byte (retire.commerce.next-read-family-21): sha256 pins are
    /// the pre-cutover `sources(kind)` renders for both sides, probes and
    /// journal unions included; zero binds on the validated fragment channel.
    #[test]
    fn finance_record_source_fragments_keep_their_exact_literals() {
        for (kind, sql, digest) in [
            (
                RD_FINANCE_RECORD_SALES_INVOICE,
                SQL_FINANCE_RECORD_SALES_INVOICE,
                "0f2ea4453e74d9ca57b586d736acaaaade5a46ec94b7d70526ae9f3c3c09775b",
            ),
            (
                RD_FINANCE_RECORD_SALES_JOURNAL,
                SQL_FINANCE_RECORD_SALES_JOURNAL,
                "8870be6a4188dba7f206b8f5dc93dcdaddc2c1d846af265600f9be99e9c6dacb",
            ),
            (
                RD_FINANCE_RECORD_SALES_PAYMENT,
                SQL_FINANCE_RECORD_SALES_PAYMENT,
                "786f0c7add720451ac1e6df232ee349b801c8511686fca4926f07504432e9148",
            ),
            (
                RD_FINANCE_RECORD_SALES_REFUND,
                SQL_FINANCE_RECORD_SALES_REFUND,
                "7e85d736846f47de55a9529e43b522d1043d6fdb542ee2b83f605d9e3ab1765b",
            ),
            (
                RD_FINANCE_RECORD_SALES_SUPPLIER_BATCH,
                SQL_FINANCE_RECORD_SALES_SUPPLIER_BATCH,
                "d62e21035ec88e311d63aadb21b772b297313f4f05641cc2992d4817f9902cbd",
            ),
            (
                RD_FINANCE_RECORD_PURCHASE_INVOICE,
                SQL_FINANCE_RECORD_PURCHASE_INVOICE,
                "d3ead6294e0fc1ab1cb923a11ecb646b27a6981dc2bb24c2a44617a09d778dd5",
            ),
            (
                RD_FINANCE_RECORD_PURCHASE_JOURNAL,
                SQL_FINANCE_RECORD_PURCHASE_JOURNAL,
                "5fa1ccdb1d11434530746c5dd31fd87dbfb6a6f95279455a072ec26f6cd95b38",
            ),
            (
                RD_FINANCE_RECORD_PURCHASE_PAYMENT,
                SQL_FINANCE_RECORD_PURCHASE_PAYMENT,
                "213eb6c5604038b9728500444fa1cc095262102715feaea0d9ee782b14b989cc",
            ),
            (
                RD_FINANCE_RECORD_PURCHASE_REFUND,
                SQL_FINANCE_RECORD_PURCHASE_REFUND,
                "c27e8e4e5bf109fe6c1161ef46ea5e8175ead3e9f7060b911841c9a1ec7e5068",
            ),
            (
                RD_FINANCE_RECORD_PURCHASE_SUPPLIER_BATCH,
                SQL_FINANCE_RECORD_PURCHASE_SUPPLIER_BATCH,
                "3482fd86fc167a41c69de7a88f9e0c60560f4971bf8afe104f68a9c7c99e8cfc",
            ),
        ] {
            let fragment = source_fragment(kind).expect("finance record fragment");
            assert_eq!(fragment.sql, sql, "{kind}");
            assert_eq!(fragment.bind_count, 0, "{kind}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains('?'), "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(sql.as_bytes())),
                digest,
                "{kind}"
            );
            let routed = read_statement(kind).expect("fragment route");
            assert_eq!(routed.sql, sql, "{kind}");
            assert_eq!(routed.bind_count, 0, "{kind}");
        }
        assert_eq!(SOURCE_FRAGMENTS.len(), 73);
    }

    /// Landed-cost receipt-source fragment keeps the retired TypeScript
    /// template byte-for-byte (retire.commerce.next-read-family-4): sha256
    /// pin is the pre-cutover `commerceLandedCostReceiptSources` render;
    /// zero binds on the validated fragment channel. The standalone receipt
    /// read keeps its exact wrapped SQL and four binds.
    #[test]
    fn landed_cost_receipt_source_fragment_keeps_its_exact_literal() {
        let fragment =
            source_fragment(RD_LANDED_COST_RECEIPT_SOURCES).expect("receipt sources fragment");
        assert_eq!(fragment.sql, SQL_LANDED_COST_RECEIPT_SOURCES);
        assert_eq!(fragment.bind_count, 0);
        assert_eq!(fragment.sql.len(), 1232);
        assert!(!fragment.sql.contains(';'));
        assert!(!fragment.sql.contains('?'));
        assert_eq!(
            format!("{:x}", Sha256::digest(fragment.sql.as_bytes())),
            "7da9dbebad1f05c432080c13cbae96fc9ec3e949f0129883640d00761d4256bc"
        );
        let routed = read_statement(RD_LANDED_COST_RECEIPT_SOURCES).expect("fragment route");
        assert_eq!(routed.sql, SQL_LANDED_COST_RECEIPT_SOURCES);
        assert_eq!(routed.bind_count, 0);
        assert_eq!(SOURCE_FRAGMENTS.len(), 73);
        let receipt = read_statement(RD_LANDED_COST_RECEIPT).expect("receipt read");
        assert_eq!(receipt.sql, SQL_LANDED_COST_RECEIPT);
        assert_eq!(receipt.bind_count, 4);
        assert_eq!(receipt.sql.matches('?').count(), 4);
        assert_eq!(
            format!("{:x}", Sha256::digest(receipt.sql.as_bytes())),
            "ec58cbdc0a7e3d165507509af8d69dc0229641fa8d5fb7a97a1ec108afcf4e70"
        );
        assert_eq!(
            receipt.sql,
            format!(
                "SELECT id,order_id,company_id,branch_id,warehouse_id,journal_id,warehouse_active,witness::text witness FROM ({}) actual_receipt WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)",
                SQL_LANDED_COST_RECEIPT_SOURCES
            )
        );
        assert!(source_fragment(RD_LANDED_COST_RECEIPT).is_none());
    }

    /// Source-scope fragments keep the retired TypeScript
    /// `commerceSourceReadScope` renders byte-for-byte
    /// (retire.commerce.next-read-family-24): sha256 pins are the
    /// pre-cutover compositions over the commercial history predicates
    /// (`sales` v1 for `sales.quotes`/`sales.orders`, `supply` v1 for
    /// `supply.purchasing`, no dependencies), the retained clock fragment
    /// and the identity assignment guard. Allowed arms carry the seven
    /// caller binds (branch/department duplicated, then assignment,
    /// user, role); denied arms carry none.
    #[test]
    fn source_scope_fragments_keep_their_exact_literals() {
        let cases: [(&str, &str, usize, usize, &str); 6] = [
            (
                RD_SOURCE_SCOPE_STAFF,
                SQL_SOURCE_SCOPE_STAFF,
                2622,
                7,
                "ac932afaeea02c94a421a87095c759456cc64178cdbdb5026eec40d7e7c5ff0b",
            ),
            (
                RD_SOURCE_SCOPE_STAFF_READ_DENIED,
                SQL_SOURCE_SCOPE_STAFF_READ_DENIED,
                54,
                0,
                "c1092de05b4b90fc411c6a5caac5ae1b6f967658fc51c0533eede5d62d37d573",
            ),
            (
                RD_SOURCE_SCOPE_INBOX,
                SQL_SOURCE_SCOPE_INBOX,
                2568,
                7,
                "0af395eb9445cbfe17c2f39310d3793416ff787b38caa5071e3ed38667a0d414",
            ),
            (
                RD_SOURCE_SCOPE_INBOX_READ_DENIED,
                SQL_SOURCE_SCOPE_INBOX_READ_DENIED,
                36,
                0,
                "7d5d4a621ac1eca86404c73b724a54ad4eca849d08aeb1eb25042fae2e200b2e",
            ),
            (
                RD_SOURCE_SCOPE_RECORDS,
                SQL_SOURCE_SCOPE_RECORDS,
                2677,
                7,
                "6e95ecd9c32a4bdf1288e8f31a16a0c509289636885fd2a098f4869e15110592",
            ),
            (
                RD_SOURCE_SCOPE_RECORDS_READ_DENIED,
                SQL_SOURCE_SCOPE_RECORDS_READ_DENIED,
                120,
                0,
                "120cd111856c459e8d8b25b7a856e2961d1c866da39a30ae08ad43855843b86b",
            ),
        ];
        for (kind, sql, len, binds, sha) in cases {
            let fragment = source_fragment(kind).unwrap_or_else(|| panic!("{kind} fragment"));
            assert_eq!(fragment.sql, sql, "{kind}");
            assert_eq!(fragment.bind_count, 0, "{kind}");
            assert_eq!(fragment.sql.len(), len, "{kind}");
            assert_eq!(fragment.sql.matches('?').count(), binds, "{kind}");
            assert!(!fragment.sql.contains(';'), "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(fragment.sql.as_bytes())),
                sha,
                "{kind}"
            );
            let routed = read_statement(kind).expect("fragment route");
            assert_eq!(routed.sql, sql, "{kind}");
            assert_eq!(routed.bind_count, 0, "{kind}");
        }
        assert_eq!(SOURCE_FRAGMENTS.len(), 73);
        assert!(source_fragment(RD_SOURCE_SCOPE_STAFF).is_some());
        assert!(SQL_SOURCE_SCOPE_STAFF.contains(
            "o.id=staff_notifications.record_id AND o.company_id=staff_notifications.company_id"
        ));
        assert!(SQL_SOURCE_SCOPE_INBOX.contains("o.id=e.source_id AND o.company_id=e.company_id"));
        assert!(SQL_SOURCE_SCOPE_RECORDS.contains("(module_id IN ('sales','procurement') AND EXISTS(SELECT 1 FROM commerce_orders o WHERE o.id=workspace_records.id))"));
        assert_eq!(
            SQL_SOURCE_SCOPE_STAFF_READ_DENIED,
            "NOT (staff_notifications.record_type='commerce_order')"
        );
        assert_eq!(
            SQL_SOURCE_SCOPE_INBOX_READ_DENIED,
            "NOT (e.source_type='commerce_order')"
        );
        assert_eq!(
            SQL_SOURCE_SCOPE_RECORDS_READ_DENIED,
            "NOT ((module_id IN ('sales','procurement') AND EXISTS(SELECT 1 FROM commerce_orders o WHERE o.id=workspace_records.id)))"
        );
    }

    /// Posting-proof fragments keep the retired TypeScript literals
    /// byte-for-byte (retire.commerce.next-read-family-25): sha256 pins are
    /// the pre-cutover renders with marker literals substituted; the
    /// sales-goods pin is the retired composed head over the dedupe tail.
    /// Zero binds on every arm.
    #[test]
    fn posting_proof_fragments_keep_their_exact_literals() {
        let cases: [(&str, &str, usize, &str); 3] = [
            (
                RD_MANUFACTURING_POSTING_RECEIPT_ROWS,
                SQL_MANUFACTURING_POSTING_RECEIPT_ROWS,
                1047,
                "6da4ebca174056bd8de04bc1afc2edccdc3fea8f36fde7d31e120dbbc6e4f237",
            ),
            (
                RD_SERVICE_PARTS_POSTING_SOURCE_ROWS,
                SQL_SERVICE_PARTS_POSTING_SOURCE_ROWS,
                1184,
                "f1eafb4162ec820cd6b83dcd8c395c14c2189e136bf07c16baae35424e0b8568",
            ),
            (
                RD_SALES_GOODS_POSTING_SOURCES,
                SQL_SALES_GOODS_POSTING_SOURCES,
                129,
                "8258a0271d13a641e452149fd3f596c5847f353e6716f2509471b55e76956f4e",
            ),
        ];
        for (kind, sql, len, sha) in cases {
            let fragment = source_fragment(kind).unwrap_or_else(|| panic!("{kind} fragment"));
            assert_eq!(fragment.sql, sql, "{kind}");
            assert_eq!(fragment.bind_count, 0, "{kind}");
            assert_eq!(fragment.sql.len(), len, "{kind}");
            assert_eq!(fragment.sql.matches('?').count(), 0, "{kind}");
            assert!(!fragment.sql.contains(';'), "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(fragment.sql.as_bytes())),
                sha,
                "{kind}"
            );
            let routed = read_statement(kind).expect("fragment route");
            assert_eq!(routed.sql, sql, "{kind}");
            assert_eq!(routed.bind_count, 0, "{kind}");
        }
        assert_eq!(SOURCE_FRAGMENTS.len(), 73);
        assert!(
            SQL_SALES_GOODS_POSTING_SOURCES.starts_with("SELECT f.id,f.invoice_id,o.company_id ")
        );
        assert!(SQL_SALES_GOODS_POSTING_SOURCES.ends_with(SQL_DEDUPE_SALES_FULFILLMENT_FROM));
    }

    /// Dedupe closed projections, sales tail and guarded production render
    /// keep the retired TypeScript texts byte-for-byte
    /// (retire.commerce.next-read-family-22): sha256 pins are the r30/r31
    /// pre-cutover oracles. Zero binds on the validated fragment channel;
    /// the guarded render carries its exact two binds in `STATEMENTS`.
    #[test]
    fn dedupe_projection_fragments_keep_their_exact_literals() {
        for (kind, sql, len, digest) in [
            (
                RD_DEDUPE_FULFILLMENTS,
                SQL_DEDUPE_FULFILLMENTS,
                155usize,
                "213bec0706570309aa8c974f265f437e6dde94921d271e15ba49207a3764a049",
            ),
            (
                RD_DEDUPE_ORDERS,
                SQL_DEDUPE_ORDERS,
                399usize,
                "c5252f07fdcef67b1422d4353b3e028b7056f5994e268446ce595fc249ba64fa",
            ),
            (
                RD_DEDUPE_PRODUCTS,
                SQL_DEDUPE_PRODUCTS,
                126usize,
                "8f508829cb9dd4d2016ab9a0cd88735945b16209bbb954d40c63a1f43f90c819",
            ),
            (
                RD_DEDUPE_RETURNS,
                SQL_DEDUPE_RETURNS,
                426usize,
                "872274038cdf09046c16f73660b6c5e6f6ef1d9b20e2bf2e766fe874460ef7e4",
            ),
            (
                RD_DEDUPE_SETTINGS,
                SQL_DEDUPE_SETTINGS,
                258usize,
                "e57c0e7e49dbe7f8eeb491e2fed08427394e3305053a9abeb022628072925e69",
            ),
            (
                RD_DEDUPE_WAREHOUSES,
                SQL_DEDUPE_WAREHOUSES,
                94usize,
                "9135b6953a5925a4f5a9a188c4cd40f5b94a5a4a95b87545abddf70b896f15f9",
            ),
            (
                RD_DEDUPE_FULFILLMENT_LINES,
                SQL_DEDUPE_FULFILLMENT_LINES,
                153usize,
                "879557cb95bce08bc41147c0c97abe4c8c238ecf9311ef3468aff3e6d7538695",
            ),
            (
                RD_DEDUPE_FULFILLMENT_EVIDENCE,
                SQL_DEDUPE_FULFILLMENT_EVIDENCE,
                98usize,
                "971d10a8e73be458f3da3c303b5e996a411359a5575472ad0d5b8c212f7aa286",
            ),
            (
                RD_DEDUPE_ORDER_LINES,
                SQL_DEDUPE_ORDER_LINES,
                207usize,
                "5c9dda705f1b4e5d3825561dbce6fe6c40d92a5454924070e92d52fb8ce0b4b9",
            ),
            (
                RD_DEDUPE_FULFILLMENTS_WITH_COMPLETION,
                SQL_DEDUPE_FULFILLMENTS_WITH_COMPLETION,
                191usize,
                "e06e79d6c108f51bc50a6060657c5966a93f12b179f5217167bac54219652794",
            ),
            (
                RD_DEDUPE_SALES_FULFILLMENT_FROM,
                SQL_DEDUPE_SALES_FULFILLMENT_FROM,
                91usize,
                "c700cfe2aad01d3feea47df3d5beaaa6338e8f25280ff668852f9f7140b4efa3",
            ),
        ] {
            let fragment = source_fragment(kind).expect("dedupe fragment");
            assert_eq!(fragment.sql, sql, "{kind}");
            assert_eq!(fragment.bind_count, 0, "{kind}");
            assert_eq!(sql.len(), len, "{kind}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains('?'), "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(sql.as_bytes())),
                digest,
                "{kind}"
            );
            let routed = read_statement(kind).expect("fragment route");
            assert_eq!(routed.sql, sql, "{kind}");
            assert_eq!(routed.bind_count, 0, "{kind}");
        }
        assert_eq!(SOURCE_FRAGMENTS.len(), 73);
        assert_ne!(SQL_DEDUPE_PRODUCTS, SQL_PROJECTION_PRODUCTS);
        assert_ne!(SQL_DEDUPE_ORDER_LINES, SQL_PROJECTION_ORDER_LINES);
        let guarded = read_statement(RD_DEDUPE_RETURNS_PENDING_REFUND_COUNT).expect("guarded read");
        assert_eq!(guarded.sql, SQL_DEDUPE_RETURNS_PENDING_REFUND_COUNT);
        assert_eq!(guarded.bind_count, 2);
        assert!(source_fragment(RD_DEDUPE_RETURNS_PENDING_REFUND_COUNT).is_none());
        assert_eq!(SQL_DEDUPE_RETURNS_PENDING_REFUND_COUNT.len(), 97);
        assert_eq!(
            format!(
                "{:x}",
                Sha256::digest(SQL_DEDUPE_RETURNS_PENDING_REFUND_COUNT.as_bytes())
            ),
            "4e4f2f7adfe6c45df23c6b68197af016e729bd6ce49bd68d81ed9c4d717842c0"
        );
        assert_eq!(STATEMENTS.len(), 245);
    }

    /// The four inline Inventory/executive projection fragments are owned
    /// byte-for-byte in Rust while cross-owner consumers still embed the TS
    /// text; routed as fragments with exact zero binds (validated channel).
    #[test]
    fn executive_projection_fragments_keep_their_exact_literals() {
        for (kind, sql) in [
            (RD_PROJECTION_ORDER_LINES, SQL_PROJECTION_ORDER_LINES),
            (RD_PROJECTION_PRODUCTS, SQL_PROJECTION_PRODUCTS),
            (RD_PROJECTION_RETURN_LINES, SQL_PROJECTION_RETURN_LINES),
            (
                RD_PROJECTION_RETURN_LOT_ALLOCATIONS,
                SQL_PROJECTION_RETURN_LOT_ALLOCATIONS,
            ),
        ] {
            let fragment = source_fragment(kind).expect("projection fragment");
            assert_eq!(fragment.sql, sql, "{kind}");
            assert_eq!(fragment.bind_count, 0, "{kind}");
            assert!(sql.starts_with("SELECT \""), "{kind}");
            assert!(!sql.contains('?'), "{kind}");
            let routed = read_statement(kind).expect("fragment route");
            assert_eq!(routed.sql, sql, "{kind}");
            assert_eq!(routed.bind_count, 0, "{kind}");
        }
    }

    /// Validated fragment channel + scheduled-fragment contract heads:
    /// every SOURCE_FRAGMENTS kind resolves through read_statement with zero
    /// binds and byte-identical SQL; unknown kinds fail closed. The family-26
    /// contract consts are pinned byte-for-byte against the retired
    /// TypeScript literals here and by
    /// tests/unit/commerce/native-commerce-posting-fragments.test.ts.
    #[test]
    fn source_fragments_route_with_exact_zero_binds_and_contract_heads_hold() {
        for fragment in SOURCE_FRAGMENTS {
            let routed = read_statement(fragment.kind).expect("fragment route");
            assert_eq!(routed.kind, fragment.kind);
            assert_eq!(routed.sql, fragment.sql);
            assert_eq!(routed.bind_count, 0);
            assert!(!routed.sql.contains(';'), "{}", fragment.kind);
        }
        assert!(read_statement("commerce_rd_projection_unknown").is_none());
        // Byte pins: the exact retired TS COMMERCE_SCHEDULED_FRAGMENT_CONTRACT
        // fields (existsHead / engPrefix / engTail / prodTail).
        assert_eq!(
            COMMERCE_SCHEDULED_FEATURE_EXISTS_HEAD,
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={company} AND f.module_id='{module}' AND "
        );
        assert_eq!(COMMERCE_SCHEDULED_FEATURE_ENG_PREFIX, "(SELECT (");
        assert_eq!(
            COMMERCE_SCHEDULED_FEATURE_ENG_TAIL,
            "FROM (SELECT {company}::text company_id) engineering_subject)"
        );
        assert_eq!(COMMERCE_SCHEDULED_FEATURE_PROD_TAIL, "AND FALSE)) END))");
        for (kind, sql) in [
            (
                RD_SCHEDULED_FEATURE_EXISTS_HEAD,
                COMMERCE_SCHEDULED_FEATURE_EXISTS_HEAD,
            ),
            (
                RD_SCHEDULED_FEATURE_ENG_PREFIX,
                COMMERCE_SCHEDULED_FEATURE_ENG_PREFIX,
            ),
            (
                RD_SCHEDULED_FEATURE_ENG_TAIL,
                COMMERCE_SCHEDULED_FEATURE_ENG_TAIL,
            ),
            (
                RD_SCHEDULED_FEATURE_PROD_TAIL,
                COMMERCE_SCHEDULED_FEATURE_PROD_TAIL,
            ),
        ] {
            let routed = read_statement(kind).expect("scheduled fragment route");
            assert_eq!(routed.sql, sql, "{kind}");
            assert_eq!(routed.bind_count, 0, "{kind}");
            let fragment = source_fragment(kind).expect("scheduled fragment");
            assert_eq!(fragment.sql, sql, "{kind}");
        }
    }

    /// Fam27 fragments keep their exact retired TypeScript literals
    /// (retire.commerce.next-read-family-27): the CRM order-source read
    /// (98 bytes) and the quality origin-rows union (3269 bytes, the same
    /// body `SQL_QUALITY_ORIGIN_ROW` wraps). Both ride the validated
    /// zero-bind fragment channel; registry census grows 71 to 73.
    #[test]
    fn fam27_crm_and_quality_origin_fragments_keep_their_exact_literals() {
        let crm = source_fragment(RD_CRM_ORDER_SOURCES).expect("crm order sources fragment");
        assert_eq!(
            crm.sql,
            "SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders"
        );
        assert_eq!(crm.bind_count, 0);
        assert_eq!(crm.sql.len(), 98);
        assert!(!crm.sql.contains(';'));
        assert!(!crm.sql.contains('?'));
        assert_eq!(
            format!("{:x}", Sha256::digest(crm.sql.as_bytes())),
            "9404f9d84df7ad830249895408785d33322597d325fff968d1136e4c3646cc03"
        );
        assert_eq!(
            read_statement(RD_CRM_ORDER_SOURCES).expect("crm route").sql,
            crm.sql
        );
        let rows = source_fragment(RD_QUALITY_ORIGIN_ROWS).expect("quality origin rows fragment");
        assert_eq!(rows.sql, SQL_QUALITY_ORIGIN_ROWS);
        assert_eq!(rows.bind_count, 0);
        assert_eq!(rows.sql.len(), 3269);
        assert!(!rows.sql.contains(';'));
        assert!(!rows.sql.contains('?'));
        assert_eq!(
            format!("{:x}", Sha256::digest(rows.sql.as_bytes())),
            "62ebdfc70ab40310bbd8329799001d9c9578bb70eacd7c629a84bce4b933f022"
        );
        assert_eq!(
            read_statement(RD_QUALITY_ORIGIN_ROWS)
                .expect("rows route")
                .sql,
            rows.sql
        );
        assert_eq!(
            SQL_QUALITY_ORIGIN_ROW,
            format!(
                "SELECT kind,owner_id,source_id,quantity_milli,value_minor FROM ({}) origin WHERE kind=? AND hold_id=? AND company_id=? AND branch_id=? AND warehouse_id=? AND product_id=? AND lot_id IS NOT DISTINCT FROM ?::text AND quantity_milli=? AND (kind='receipt' OR (source_id=? AND created_by=?))",
                SQL_QUALITY_ORIGIN_ROWS
            )
        );
        assert_eq!(SOURCE_FRAGMENTS.len(), 73);
    }

    /// The two r26 attachment source-image reads share a byte-exact head and
    /// differ only in the trailing quote/sale kind predicate; both carry the
    /// ID and company binds in their retired wire order.
    #[test]
    fn attachment_order_source_images_keep_their_exact_literals() {
        let head = "SELECT to_jsonb(source)::text image FROM commerce_orders source WHERE source.id=? AND source.company_id=?";
        let support = read_statement(RD_SUPPORT_ORDER_SOURCE_IMAGE).expect("support image read");
        let crm = read_statement(RD_CRM_ORDER_SOURCE_IMAGE).expect("crm image read");
        assert_eq!(support.sql, head);
        assert_eq!(
            support_order_source_image_sql!("$1", "$2"),
            "SELECT to_jsonb(source)::text image FROM commerce_orders source WHERE source.id=$1 AND source.company_id=$2"
        );
        assert_eq!(
            crm.sql,
            format!("{head} AND source.kind IN ('quote','sales')")
        );
        for statement in [support, crm] {
            assert_eq!(statement.bind_count, 2);
            assert_eq!(statement.sql.matches('?').count(), 2);
            assert!(statement.sql.starts_with("SELECT "));
            assert!(!statement.sql.contains(';'));
            assert!(!statement.sql.contains("FOR UPDATE"));
        }
    }

    /// The two r27 settings-image reads differ only in the company predicate
    /// alias; both keep the retired literal byte-for-byte with one company bind.
    #[test]
    fn posting_setup_settings_image_reads_keep_their_exact_literals() {
        let head = "SELECT to_jsonb(s)::text image FROM commerce_settings s WHERE ";
        let expense = read_statement(RD_EXPENSE_SETTINGS_IMAGE).expect("expense image read");
        let mfg = read_statement(RD_MFG_EXISTING_SETTINGS_IMAGE).expect("mfg image read");
        assert_eq!(expense.sql, format!("{head}s.company_id=?"));
        assert_eq!(mfg.sql, format!("{head}company_id=?"));
        for statement in [expense, mfg] {
            assert_eq!(statement.bind_count, 1);
            assert_eq!(statement.sql.matches('?').count(), 1);
            assert!(statement.sql.starts_with("SELECT "));
            assert!(!statement.sql.contains(';'));
            assert!(!statement.sql.contains("FOR UPDATE"));
        }
    }

    /// The two r30 receipt-image reads share a byte-exact head and differ only
    /// in their WHERE tail and ORDER BY; each keeps its retired literal and the
    /// exact five-bind wire order of its call site.
    #[test]
    fn posting_setup_receipt_image_reads_keep_their_exact_literals() {
        let head = "SELECT to_jsonb(r)::text image FROM command_receipts r WHERE ";
        let expense = read_statement(RD_EXPENSE_RECEIPT_IMAGE).expect("expense receipt image read");
        let mfg = read_statement(RD_MFG_EXISTING_RECEIPT_IMAGE).expect("mfg receipt image read");
        assert_eq!(
            expense.sql,
            format!(
                "{head}r.command_id=? AND r.operation=? AND r.actor_id=? AND r.record_id=? AND r.authority_json::jsonb->>'companyId'=?"
            )
        );
        assert_eq!(
            mfg.sql,
            format!(
                "{head}r.operation=? AND r.record_id=? AND r.authority_json::jsonb->>'companyId'=? AND (?::text IS NULL OR r.command_id=?) ORDER BY r.created_at,r.command_id LIMIT 1"
            )
        );
        for statement in [expense, mfg] {
            assert_eq!(statement.bind_count, 5);
            assert_eq!(statement.sql.matches('?').count(), 5);
            assert!(statement.sql.starts_with("SELECT "));
            assert!(!statement.sql.contains(';'));
            assert!(!statement.sql.contains("FOR UPDATE"));
        }
    }

    #[test]
    fn expense_receipt_source_image_keeps_its_exact_literal() {
        let statement = read_statement(RD_EXPENSE_RECEIPT_SOURCE_IMAGE)
            .expect("expense receipt source image read");
        assert_eq!(
            statement.sql,
            "SELECT to_jsonb(r)::text image FROM command_receipts r WHERE r.command_id=? AND (r.authority_json::jsonb->>'companyId'=? OR (r.authority_json::jsonb->>'companyId' IS NULL AND r.actor_id=?))"
        );
        assert_eq!(statement.bind_count, 3);
        assert_eq!(statement.sql.matches('?').count(), 3);
        assert!(statement.sql.starts_with("SELECT "));
        assert!(!statement.sql.contains(';'));
    }

    /// The two r28 selectors share a head but differ in predicate and order;
    /// both keep the retired literal byte-for-byte with one company bind.
    #[test]
    fn inventory_count_product_selectors_keep_their_exact_literals() {
        let head = "SELECT id,sku,name,unit,tracking_mode FROM commerce_products WHERE company_id=? AND status='active'";
        let stock = read_statement(RD_COUNT_ACTIVE_STOCK_PRODUCTS).expect("stock selector");
        let active = read_statement(RD_COUNT_ACTIVE_PRODUCTS).expect("active selector");
        assert_eq!(
            stock.sql,
            format!("{head} AND item_type='stock' ORDER BY sku,id")
        );
        assert_eq!(active.sql, format!("{head} ORDER BY sku"));
        for statement in [stock, active] {
            assert_eq!(statement.bind_count, 1);
            assert_eq!(statement.sql.matches('?').count(), 1);
            assert!(statement.sql.starts_with("SELECT "));
            assert!(!statement.sql.contains(';'));
            assert!(!statement.sql.contains("FOR UPDATE"));
        }
    }

    /// r16 order/fulfillment/return and production source reads keep their
    /// retired literals, bind order and multiline whitespace.
    #[test]
    fn order_fulfillment_and_production_reads_keep_their_exact_literals() {
        for (kind, sql, binds) in [
            (RD_ORDER_LINE_BY_ORDER, SQL_ORDER_LINE_BY_ORDER, 2usize),
            (
                RD_FULFILLMENT_LINE_SOURCE,
                SQL_FULFILLMENT_LINE_SOURCE,
                2usize,
            ),
            (
                RD_RETURN_FULFILLMENT_LINE_TOTALS,
                SQL_RETURN_FULFILLMENT_LINE_TOTALS,
                1usize,
            ),
            (
                RD_RETURN_ALLOCATION_TOTALS,
                SQL_RETURN_ALLOCATION_TOTALS,
                1usize,
            ),
            (RD_RETURN_LINES_EVIDENCE, SQL_RETURN_LINES_EVIDENCE, 1usize),
            (RD_FULFILLMENT_BY_ORDER, SQL_FULFILLMENT_BY_ORDER, 1usize),
            (RD_ORDER_LINE_PRODUCT, SQL_ORDER_LINE_PRODUCT, 2usize),
            (
                RD_ORDER_LINE_FULFILLMENT_TOTALS,
                SQL_ORDER_LINE_FULFILLMENT_TOTALS,
                1usize,
            ),
            (RD_FULFILLMENT, SQL_FULFILLMENT, 2usize),
            (RD_FULFILLMENT_TOTALS, SQL_FULFILLMENT_TOTALS, 1usize),
            (RD_FULFILLMENT_ORDER_ID, SQL_FULFILLMENT_ORDER_ID, 2usize),
            (RD_PRODUCTION_PRODUCTS, SQL_PRODUCTION_PRODUCTS, 1usize),
            (
                RD_PRODUCTION_DEMAND_SOURCES,
                SQL_PRODUCTION_DEMAND_SOURCES,
                3usize,
            ),
            (
                RD_PRODUCTION_DEMAND_SOURCE,
                SQL_PRODUCTION_DEMAND_SOURCE,
                5usize,
            ),
            (
                RD_PRODUCTION_INCOMING_SUPPLY,
                SQL_PRODUCTION_INCOMING_SUPPLY,
                4usize,
            ),
            (
                RD_TRANSFER_ACTIVE_WAREHOUSES,
                SQL_TRANSFER_ACTIVE_WAREHOUSES,
                1usize,
            ),
            (RD_FLOW_SERVICE_ORDER, SQL_FLOW_SERVICE_ORDER, 2usize),
            (
                RD_FLOW_FULFILLMENT_PENDING,
                SQL_FLOW_FULFILLMENT_PENDING,
                2usize,
            ),
            (
                RD_FLOW_DEFINITIONS_READY,
                SQL_FLOW_DEFINITIONS_READY,
                2usize,
            ),
            (
                RD_FLOW_DEFINITIONS_STOCK_GL,
                SQL_FLOW_DEFINITIONS_STOCK_GL,
                2usize,
            ),
            (RD_FLOW_PARENT, SQL_FLOW_PARENT, 2usize),
        ] {
            let plan = read_statement(kind).expect("r16 owner read");
            assert_eq!(plan.sql, sql, "{kind}");
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(sql.matches('?').count(), binds, "{kind}");
            assert!(sql.starts_with("SELECT "), "{kind}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains("FOR UPDATE"), "{kind}");
        }
        assert_eq!(
            SQL_ORDER_LINE_BY_ORDER,
            "SELECT * FROM commerce_order_lines WHERE id=? AND order_id=?"
        );
        assert_eq!(
            SQL_FULFILLMENT_ORDER_ID,
            "SELECT f.order_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=?"
        );
        assert!(
            SQL_PRODUCTION_DEMAND_SOURCES
                .contains("\n          FROM commerce_orders o JOIN commerce_order_lines l")
        );
        assert!(
            SQL_PRODUCTION_DEMAND_SOURCE
                .contains("\n      FROM commerce_orders o JOIN commerce_order_lines l")
        );
        assert!(
            SQL_PRODUCTION_INCOMING_SUPPLY
                .contains("\n        FROM commerce_orders o JOIN commerce_order_lines l")
        );
    }

    /// r32: attachment, return, workflow and Sales service source witnesses
    /// keep their retired literals, bind order and spaces byte-for-byte.
    #[test]
    fn order_attachment_return_and_service_sources_keep_their_exact_literals() {
        for (kind, sql, binds) in [
            (
                RD_ORDER_ATTACHMENT_PURCHASE,
                SQL_ORDER_ATTACHMENT_PURCHASE,
                2usize,
            ),
            (
                RD_ORDER_ATTACHMENT_QUOTE_SALES,
                SQL_ORDER_ATTACHMENT_QUOTE_SALES,
                2usize,
            ),
            (RD_POLICY_SALES_DELIVERY, SQL_POLICY_SALES_DELIVERY, 2usize),
            (RD_POLICY_PURCHASE_ORDER, SQL_POLICY_PURCHASE_ORDER, 2usize),
            (RD_FULFILLMENT_CURRENT, SQL_FULFILLMENT_CURRENT, 3usize),
            (RD_RETURN_STOCK_LINES, SQL_RETURN_STOCK_LINES, 1usize),
            (
                RD_RETURN_VERSION_BY_COMPANY,
                SQL_RETURN_VERSION_BY_COMPANY,
                2usize,
            ),
            (RD_ORDER_STATE_VERSION, SQL_ORDER_STATE_VERSION, 2usize),
            (RD_PRODUCT_SOURCE_IMAGE, SQL_PRODUCT_SOURCE_IMAGE, 2usize),
            (
                RD_PRODUCT_CREATE_RECEIPT,
                SQL_PRODUCT_CREATE_RECEIPT,
                4usize,
            ),
            (RD_SERVICE_PRODUCTS, SQL_SERVICE_PRODUCTS, 1usize),
            (
                RD_GUARD_FULFILLMENT_ORDER_VERSION,
                SQL_GUARD_FULFILLMENT_ORDER_VERSION,
                3usize,
            ),
            (
                RD_GUARD_ORDER_CONFIRMED_VERSION,
                SQL_GUARD_ORDER_CONFIRMED_VERSION,
                3usize,
            ),
            (
                RD_GUARD_SALES_SOURCE_ORDER,
                SQL_GUARD_SALES_SOURCE_ORDER,
                3usize,
            ),
            (
                RD_GUARD_RETURN_CREDIT_CAPACITY,
                SQL_GUARD_RETURN_CREDIT_CAPACITY,
                3usize,
            ),
            (RD_GUARD_RETURN_VERSION, SQL_GUARD_RETURN_VERSION, 3usize),
        ] {
            let plan = read_statement(kind).expect("r32 owner read");
            assert_eq!(plan.sql, sql, "{kind}");
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(sql.matches('?').count(), binds, "{kind}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains("FOR UPDATE"), "{kind}");
        }
        assert_eq!(
            SQL_ORDER_ATTACHMENT_PURCHASE,
            "SELECT company_id,branch_id,department_id,version,state FROM commerce_orders WHERE id=? AND company_id=? AND kind='purchase'"
        );
        assert_eq!(
            SQL_ORDER_ATTACHMENT_QUOTE_SALES,
            "SELECT company_id,branch_id,department_id,version FROM commerce_orders WHERE id=? AND company_id=? AND kind IN ('quote','sales')"
        );
        assert_eq!(
            SQL_RETURN_STOCK_LINES,
            "SELECT 1 FROM commerce_return_lines r JOIN commerce_fulfillment_lines f ON f.id=r.fulfillment_line_id JOIN commerce_order_lines l ON l.id=f.order_line_id WHERE r.return_id=? AND l.item_type!='service' LIMIT 1"
        );
        assert_eq!(
            SQL_PRODUCT_CREATE_RECEIPT,
            "SELECT to_jsonb(r)::text source FROM command_receipts r WHERE command_id=? AND operation='commerce.products.create' AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"
        );
        assert_eq!(
            SQL_SERVICE_PRODUCTS,
            "SELECT id,sku,name,unit,price_minor, tax_bps,status,version FROM commerce_products WHERE company_id=? AND item_type='service' AND tracking_mode='none' ORDER BY sku,id"
        );
        assert_eq!(
            SQL_GUARD_RETURN_CREDIT_CAPACITY,
            "COALESCE((SELECT SUM(r.total_minor) FROM commerce_returns r WHERE r.invoice_id=? AND r.id<>? AND r.status IN ('approved','posted')),0)=?"
        );
    }

    /// Stock, refund and flow guard/probe plans keep their retired literals,
    /// bind order and multiline whitespace.
    #[test]
    fn stock_refund_and_flow_reads_keep_their_exact_literals() {
        for (kind, sql, binds) in [
            (RD_GUARD_STOCK_ABSENT, SQL_GUARD_STOCK_ABSENT, 2usize),
            (RD_GUARD_STOCK_VERSION, SQL_GUARD_STOCK_VERSION, 3usize),
            (RD_GUARD_STOCK_SNAPSHOT, SQL_GUARD_STOCK_SNAPSHOT, 5usize),
            (RD_GUARD_STOCK_ISSUE, SQL_GUARD_STOCK_ISSUE, 5usize),
            (
                RD_GUARD_STOCK_RESERVE_AVAILABILITY,
                SQL_GUARD_STOCK_RESERVE_AVAILABILITY,
                5usize,
            ),
            (
                RD_GUARD_STOCK_WAREHOUSE_EMPTY,
                SQL_GUARD_STOCK_WAREHOUSE_EMPTY,
                1usize,
            ),
            (
                RD_GUARD_REFUND_CASH_ACCOUNT,
                SQL_GUARD_REFUND_CASH_ACCOUNT,
                5usize,
            ),
            (
                RD_GUARD_REFUND_FOREIGN_CREDIT,
                SQL_GUARD_REFUND_FOREIGN_CREDIT,
                2usize,
            ),
            (
                RD_SERVICE_REFUND_CASH_OWNER_SHAPE,
                SQL_SERVICE_REFUND_CASH_OWNER_SHAPE,
                2usize,
            ),
            (
                RD_FLOW_DEFINITIONS_READY,
                SQL_FLOW_DEFINITIONS_READY,
                2usize,
            ),
            (
                RD_FLOW_DEFINITIONS_STOCK_GL,
                SQL_FLOW_DEFINITIONS_STOCK_GL,
                2usize,
            ),
            (RD_FLOW_PARENT, SQL_FLOW_PARENT, 2usize),
        ] {
            let plan = read_statement(kind).expect("stock/refund/flow read");
            assert_eq!(plan.sql, sql, "{kind}");
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(sql.matches('?').count(), binds, "{kind}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains("FOR UPDATE"), "{kind}");
        }
        assert_eq!(
            SQL_GUARD_STOCK_ABSENT,
            "NOT EXISTS(SELECT 1 FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=?)"
        );
        assert!(SQL_GUARD_STOCK_RESERVE_AVAILABILITY.contains(
            "-COALESCE((SELECT sum(quantity_milli) FROM inventory_active_reservations WHERE warehouse_id=? AND product_id=?),0)>=?"
        ));
        assert!(
            SQL_SERVICE_REFUND_CASH_OWNER_SHAPE
                .contains("\n JOIN commerce_returns returned ON returned.id=refund.return_id")
        );
        assert!(
            SQL_GUARD_REFUND_FOREIGN_CREDIT.contains(" AND j.status IN ('posted','reversed'))")
        );
        assert!(
            SQL_FLOW_DEFINITIONS_READY
                .contains(" AND (NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"match_id\"")
        );
        assert_eq!(
            SQL_FLOW_PARENT,
            "SELECT f.order_id FROM commerce_fulfillments f JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=f.journal_id WHERE j.id=? AND j.company_id=?"
        );
    }

    /// Hospitality-setup and POS-core catalog reads keep the exact retired
    /// TypeScript renders (census `.scratch/dev/hosp-retire/old.json`, extracted
    /// from the owner projection sources and template literals with zero
    /// rendering drift) including lengths, digests and bind counts.
    #[test]
    fn hospitality_setup_and_pos_core_catalog_reads_keep_their_exact_literals() {
        for (kind, len, binds, digest) in [
            (
                RD_HOSPITALITY_SETUP_COMMERCE,
                335usize,
                1usize,
                "6a904133d6d9be17040cff669efc685d582e5a137123df12149ccf100ba270b4",
            ),
            (
                RD_HOSPITALITY_SETUP_PRODUCTS,
                419usize,
                1usize,
                "7b0c26a3d87d138af68cbcc7d09bb281245b6720864101cf66e502c635d9d9a9",
            ),
            (
                RD_HOSPITALITY_SETUP_STOCK,
                234usize,
                2usize,
                "28818d7556bf4bf6f773b2d034aee879beb302d6284ac54a99165c30b95e03dc",
            ),
            (
                RD_POS_CORE_CATALOG_PRODUCT,
                575usize,
                3usize,
                "e4e3f11cc60efc6a555e76351bd19f1d46fef0995df0016dc628ce3d55660d9a",
            ),
        ] {
            let statement = read_statement(kind).expect("hospitality/pos-core read");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql.len(), len, "{kind}");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(statement.sql.matches('?').count(), binds, "{kind}");
            assert!(!statement.sql.contains(';'), "{kind}");
            let mut hasher = Sha256::new();
            hasher.update(statement.sql.as_bytes());
            assert_eq!(format!("{:x}", hasher.finalize()), digest, "{kind}");
        }
        // Cross-owner projections stay embedded byte-for-byte (no runtime
        // composition): finance charts, POS catalog/register, inventory stock.
        assert!(
            SQL_HOSPITALITY_SETUP_COMMERCE.contains(
                "FROM finance_charts) c ON c.id=s.chart_id AND c.company_id=s.company_id"
            )
        );
        assert!(
            SQL_HOSPITALITY_SETUP_PRODUCTS
                .contains("FROM pos_catalog) c ON c.product_id=p.id WHERE p.company_id=?")
        );
        assert!(
            SQL_HOSPITALITY_SETUP_STOCK
                .contains("FROM commerce_stock) s JOIN commerce_warehouses w")
        );
        assert!(SQL_POS_CORE_CATALOG_PRODUCT.contains(
            "FROM pos_register_catalog) rc ON rc.product_id=c.product_id AND rc.register_id=?"
        ));
        assert_eq!(
            SQL_POS_CORE_CATALOG_PRODUCT.matches("enabled=true").count(),
            2
        );
    }

    #[test]
    fn unknown_and_mismatched_read_kinds_fail_closed() {
        assert!(read_statement("SELECT 1 FROM commerce_settings").is_none());
        assert!(read_statement("").is_none());
        assert!(read_statement("commerce_rd_unknown").is_none());
        let statement = read_statement(RD_PMS_WAREHOUSE_ACTIVE).expect("warehouse read");
        assert!(statement.bind_count != 2);
    }

    #[test]
    fn warehouse_reads_keep_two_distinct_branch_positions() {
        for kind in [
            RD_WAREHOUSE_PAGE_ROWS,
            RD_WAREHOUSE_MASTER_ROWS,
            RD_WAREHOUSE_ACTIVE,
            RD_WAREHOUSES_ACTIVE,
        ] {
            let statement = read_statement(kind).expect("warehouse read");
            assert_eq!(
                statement
                    .sql
                    .matches("?::text IS NULL OR branch_id=?")
                    .count(),
                1,
                "{kind} must retain both branch bind positions"
            );
            assert_eq!(
                statement.sql.matches('?').count(),
                statement.bind_count,
                "{kind}"
            );
        }
        assert_eq!(
            read_statement(RD_WAREHOUSE_BRANCH_ACTIVE)
                .expect("branch-active read")
                .bind_count,
            2
        );
    }

    /// The commerce ten-site batch keeps every registered statement
    /// byte-exact (census `.scratch/dev/render/commerce-ten-census-r2.ts`)
    /// with its exact bind count and no statement terminator.
    #[test]
    fn commerce_ten_site_reads_keep_their_exact_literals() {
        for (kind, len, binds) in [
            (RD_SERVICE_PARTS_POSTING_ENTRY, 5607, 21usize),
            (RD_SALES_GOODS_POSTING_DOCUMENT_STATE, 2835, 1usize),
            (RD_WORK_ORDER_ACCESS_ANY, 730, 9usize),
            (RD_POSTING_SETUP_PRODUCT_ENTRY, 3534, 14usize),
            (RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_DEFAULT, 485, 7usize),
            (RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_MONTH, 489, 7usize),
            (RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_STATUS, 469, 7usize),
            (RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_BRANCH, 704, 7usize),
            (RD_EXEC_METRIC_SALES_PURCHASE_ORDERS_DEFAULT, 360, 9usize),
            (RD_EXEC_METRIC_SALES_PURCHASE_ORDERS_STATUS, 340, 9usize),
            (RD_EXEC_METRIC_SALES_PURCHASE_ORDERS_BRANCH, 586, 9usize),
            (RD_ATTACHMENT_CURRENT_SCOPE_BASE, 1154, 19usize),
            (RD_ATTACHMENT_CURRENT_SCOPE_AUTHORITY, 1400, 25usize),
            (RD_ATTACHMENT_CURRENT_SCOPE_HR, 2233, 23usize),
            (RD_ATTACHMENT_CURRENT_SCOPE_AUTHORITY_HR, 2479, 29usize),
            (RD_ATTACHMENT_SOURCE_IMAGE_PURCHASE, 3901, 2usize),
            (RD_ATTACHMENT_SOURCE_IMAGE_ORDER, 3879, 2usize),
            (RD_ATTACHMENT_SOURCE_IMAGE_DELIVERY, 3898, 2usize),
            (RD_ATTACHMENT_SOURCE_IMAGE_FULFILLMENT, 3947, 2usize),
            (RD_ATTACHMENT_SOURCE_IMAGE_RETURN, 3979, 2usize),
            (
                RD_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE,
                690,
                6usize,
            ),
            (
                RD_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE_PURCHASE,
                1280,
                9usize,
            ),
            (RD_GUARD_ATTACHMENT_FILE_SCOPE_PURCHASE, 690, 6usize),
            (RD_GUARD_ATTACHMENT_FILE_SCOPE_SALES, 687, 6usize),
            (RD_EXEC_METRIC_SALES_CANCELLATIONS_DEFAULT, 303, 7usize),
            (RD_EXEC_METRIC_SALES_CANCELLATIONS_MONTH, 350, 7usize),
            (RD_EXEC_METRIC_SALES_CANCELLATIONS_BRANCH, 521, 7usize),
            (RD_EXEC_METRIC_SALES_CANCELLATION_VALUE_DEFAULT, 398, 8usize),
            (RD_EXEC_METRIC_SALES_CANCELLATION_VALUE_MONTH, 439, 8usize),
            (RD_EXEC_METRIC_SALES_CANCELLATION_VALUE_BRANCH, 610, 8usize),
            (RD_EXEC_METRIC_OPEN_PO_RECEIPTS_DEFAULT, 442, 7usize),
            (RD_EXEC_METRIC_OPEN_PO_RECEIPTS_MONTH, 449, 7usize),
            (RD_EXEC_METRIC_OPEN_PO_RECEIPTS_STATUS, 431, 7usize),
            (RD_EXEC_METRIC_OPEN_PO_RECEIPTS_BRANCH, 666, 7usize),
            (RD_POSTING_SETUP_PRODUCT_ENTRY_SCHEDULED, 4118, 14usize),
            (RD_SERVICE_PARTS_POSTING_ENTRY_SCHEDULED, 6174, 21usize),
        ] {
            let statement = read_statement(kind).expect("commerce ten-site read");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql.len(), len, "{kind}");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(statement.sql.matches('?').count(), binds, "{kind}");
            assert!(!statement.sql.contains(';'), "{kind}");
        }
        assert_eq!(STATEMENTS.len(), 245);
    }
    /// The commerce fix wave attachment version-step writes keep their exact
    /// literals (census `.scratch/dev/render/comfix-census.ts`) in the
    /// separate writes registry: never resolvable as reads, and no read kind
    /// is resolvable as a write.
    #[test]
    fn attachment_version_step_writes_keep_their_exact_literals() {
        for (kind, len, binds, digest) in [
            (
                "commerce_write_attachment_order_version_step",
                82usize,
                3usize,
                "1be89f9c1ebb6d2ee3e26062b0e3ff54ad6abfcf6847f4fbea739847120f99ad",
            ),
            (
                "commerce_write_attachment_purchase_order_version_step",
                102usize,
                3usize,
                "fbf8e8c206b8c3425f666250877adb38051812dbaab1bec500ca1fc808effc6b",
            ),
            (
                "commerce_write_attachment_return_version_step",
                83usize,
                3usize,
                "e714a7014f85bcd4c295962280c7edb13ffda14fd783450f6bb467a61f0a9468",
            ),
            (
                "commerce_write_attachment_product_version_step",
                71usize,
                2usize,
                "0a7ba079aeec5a6867e5423e407f018be672d00a7f01331333ac38e8f35ebde2",
            ),
        ] {
            let statement = write_statement(kind).expect("registered owner write kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql.len(), len, "{kind}");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(statement.sql.matches('?').count(), binds, "{kind}");
            assert!(!statement.sql.contains(';'), "{kind}");
            assert!(is_write(kind), "{kind}");
            assert!(
                read_statement(kind).is_none(),
                "{kind} must not resolve as a read"
            );
            let mut hasher = Sha256::new();
            hasher.update(statement.sql.as_bytes());
            assert_eq!(format!("{:x}", hasher.finalize()), digest, "{kind}");
        }
        assert_eq!(WRITES.len(), 4);
        assert!(!is_write(RD_EXEC_METRIC_SALES_CANCELLATIONS_DEFAULT));
        assert!(write_statement("commerce_rd_exec_metric_sales_cancellations_default").is_none());
        assert!(write_statement("commerce_write_attachment_version_step").is_none());
    }

    /// Built posting-entry templates substitute the compiled stamp exactly
    /// four times, fail closed when unbuilt, and reject bind mismatches.
    #[test]
    fn commerce_built_templates_substitute_stamp_and_fail_closed_unbuilt() {
        let stamp = format!("release-{}", "0123456789abcdef".repeat(4));
        for (kind, binds) in [
            (RD_POSTING_SETUP_PRODUCT_ENTRY_BUILT, 14usize),
            (RD_SERVICE_PARTS_POSTING_ENTRY_BUILT, 21usize),
        ] {
            let values: Vec<serde_json::Value> =
                (0..binds).map(|_| serde_json::json!("b")).collect();
            let (sql, out_binds) =
                plan_commerce_built_with_artifact(kind, &values, &stamp).expect("built plan");
            assert_eq!(out_binds.len(), binds, "{kind}");
            assert_eq!(sql.matches('?').count(), binds, "{kind}");
            assert_eq!(sql.matches(&stamp).count(), 4, "{kind}");
            assert!(!sql.contains("__COMMERCE_RELEASE__"), "{kind}");
            assert!(
                plan_commerce_built_with_artifact(kind, &values, "unbuilt").is_none(),
                "{kind}"
            );
            assert!(
                plan_commerce_built_with_artifact(kind, &values[..binds - 1], &stamp).is_none(),
                "{kind}"
            );
            assert!(
                plan_commerce_built(kind, &values).is_none(),
                "{kind} unbuilt route wrapper"
            );
        }
        assert_eq!(release_version(), "unbuilt");
        assert!(
            plan_commerce_built_with_artifact(RD_POSTING_SETUP_PRODUCT_ENTRY, &[], "release-x")
                .is_none()
        );
    }

    /// Engineering templates assemble byte-identical SQL to the census
    /// db-list and roster renders from compact literals alone, reject
    /// malformed literals, and keep requests far below the route cap.
    #[test]
    fn commerce_eng_templates_assemble_census_renders_from_compact_literals() {
        use sha2::{Digest, Sha256};
        let run = "0123456789ab";
        let fingerprint = "a".repeat(64);
        let manifest = "b".repeat(64);
        let artifact = format!("release-{fingerprint}");
        let entries = (1..=3u32)
            .map(|i| format!("{:032x}:{}", i, 16383 + i))
            .collect::<Vec<_>>()
            .join(",");
        for (kind, binds, db_sha, roster_sha) in [
            (
                RD_POSTING_SETUP_PRODUCT_ENTRY_ENG,
                14usize,
                "fdfa0c2febb88fdac27afeb08a1335565c592a007b479065fcc29b25124aedf5",
                "83d3a2fa95b368317910d6315761ef8ece061e66295cd51e316c848ca25396a6",
            ),
            (
                RD_SERVICE_PARTS_POSTING_ENTRY_ENG,
                21usize,
                "8d4e386139647c40c8842c1071b105c1501868ce07aefe2b9b3398bf6f0d6f40",
                "88ec2e77673273c4d4e551d5d4f1bc5cab421e5b30539607cfd77c345c7f87da",
            ),
        ] {
            let base: Vec<serde_json::Value> = (0..binds).map(|_| serde_json::json!("b")).collect();
            let mut db_values = base.clone();
            db_values.extend([
                serde_json::json!(run),
                serde_json::json!(fingerprint),
                serde_json::json!(manifest),
                serde_json::json!("db"),
            ]);
            let (sql, out_binds) =
                plan_commerce_eng_with_artifact(kind, &db_values, &artifact).expect("db eng plan");
            assert_eq!(out_binds.len(), binds, "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(sql.as_bytes())),
                db_sha,
                "{kind} db sha"
            );
            let mut roster_values = base.clone();
            roster_values.extend([
                serde_json::json!(run),
                serde_json::json!(fingerprint),
                serde_json::json!(manifest),
                serde_json::json!("roster"),
                serde_json::json!(1735689600000u64),
                serde_json::json!(entries),
            ]);
            let request =
                serde_json::to_string(&serde_json::json!({"kind": kind, "values": roster_values}))
                    .unwrap();
            assert!(
                request.len() < 8192,
                "{kind} roster request {} bytes",
                request.len()
            );
            let (sql, _) = plan_commerce_eng_with_artifact(kind, &roster_values, &artifact)
                .expect("roster eng plan");
            assert_eq!(
                format!("{:x}", Sha256::digest(sql.as_bytes())),
                roster_sha,
                "{kind} roster sha"
            );
            // Rejections: unbuilt artifact, version mismatch, bad hex, bad roster.
            assert!(
                plan_commerce_eng_with_artifact(kind, &db_values, "unbuilt").is_none(),
                "{kind}"
            );
            assert!(
                plan_commerce_eng_with_artifact(kind, &db_values, "release-other").is_none(),
                "{kind}"
            );
            let mut bad_run = db_values.clone();
            bad_run[binds] = serde_json::json!("XYZ");
            assert!(
                plan_commerce_eng_with_artifact(kind, &bad_run, &artifact).is_none(),
                "{kind}"
            );
            let mut bad_roster = roster_values.clone();
            bad_roster[binds + 5] = serde_json::json!(
                "00000000000000000000000000000001:016384,00000000000000000000000000000002:16385,00000000000000000000000000000003:16386"
            );
            assert!(
                plan_commerce_eng_with_artifact(kind, &bad_roster, &artifact).is_none(),
                "{kind}"
            );
            let mut short_roster = roster_values.clone();
            short_roster[binds + 5] = serde_json::json!(
                "00000000000000000000000000000001:16384,00000000000000000000000000000002:16385"
            );
            assert!(
                plan_commerce_eng_with_artifact(kind, &short_roster, &artifact).is_none(),
                "{kind}"
            );
            assert!(
                plan_commerce_eng(kind, &db_values).is_none(),
                "{kind} unbuilt route wrapper"
            );
        }
    }

    /// Dynamic purchase-boundary planner output is byte-identical to the
    /// TypeScript-rendered assertion/observation SQL for census actors, and
    /// fails closed on unknown capability/purpose or malformed values.
    #[test]
    fn commerce_dynamic_purchase_shells_match_typescript_renders() {
        use sha2::{Digest, Sha256};
        let cases: [(&str, &str, &str, &str); 5] = [
            (
                "support.tickets",
                "history",
                "37807c66c4f86c5e12f736fd2687e619ebd6b2894e201f766f45e8681a69759c",
                "f8305b4691151ac920ae6a1447ac634950f874f28557a25513664fe538c0978f",
            ),
            (
                "support.tickets",
                "new-work",
                "4b3c80bcfe4e9c15a14c81fd156f9d3e9a23e9ef24479d7f66d3f515a4a5c1c5",
                "a6c08d00a569b64c6aea46648e5da7920ee4b70df987a17261b7348501d046c0",
            ),
            (
                "support.tickets",
                "settle-existing",
                "1a5a1b428a33a5d071b6ca62397810fb00da25ffad166f7b414677a483b12f3f",
                "bd3eac9b92cc1f6311de22b2470ea7d038410b9f7e8811d166f72b6b51e7f957",
            ),
            (
                "sales.portal",
                "history",
                "c900961d0064fca2a69e6c213ccbfa125b9a050ba524478ff0bdf1b520703869",
                "e3a9fbe58d77434a24be55ee7223709bf7a22a0ad49c12e6aaee86a95b99983a",
            ),
            (
                "sales.portal",
                "new-work",
                "95fd8fb8723b0cd8ec73136ed5a7f700e4e753e17e0dfd789f239633bb660af7",
                "98b69b68ff64b6e35a8776b391181db7f623cb65fded4c02e52be44607c93cd0",
            ),
        ];
        for (capability, purpose, assertion_sha, observation_sha) in cases {
            let values = vec![
                serde_json::json!("company-1"),
                serde_json::json!(capability),
                serde_json::json!(purpose),
            ];
            let (sql, binds) =
                plan_commerce_dynamic(RD_PURCHASE_ASSERTION_EVAL, &values).expect("assertion plan");
            assert_eq!(binds.len(), 1, "{capability} {purpose}");
            assert_eq!(
                format!("{:x}", Sha256::digest(sql.as_bytes())),
                assertion_sha,
                "{capability} {purpose} assertion"
            );
            let (sql, binds) = plan_commerce_dynamic(RD_PURCHASE_OBSERVATION_EVAL, &values)
                .expect("observation plan");
            assert_eq!(binds.len(), 3, "{capability} {purpose}");
            assert_eq!(
                format!("{:x}", Sha256::digest(sql.as_bytes())),
                observation_sha,
                "{capability} {purpose} observation"
            );
        }
        let bad_capability = vec![
            serde_json::json!("c"),
            serde_json::json!("capability'; DROP TABLE x; --"),
            serde_json::json!("history"),
        ];
        assert!(plan_commerce_dynamic(RD_PURCHASE_ASSERTION_EVAL, &bad_capability).is_none());
        let bad_purpose = vec![
            serde_json::json!("c"),
            serde_json::json!("support.tickets"),
            serde_json::json!("bogus"),
        ];
        assert!(plan_commerce_dynamic(RD_PURCHASE_ASSERTION_EVAL, &bad_purpose).is_none());
        assert!(plan_commerce_dynamic("purchase.unknown", &bad_purpose).is_none());
        assert!(plan_commerce_dynamic(RD_PURCHASE_ASSERTION_EVAL, &bad_purpose[..2]).is_none());
    }
}
