//! Native write statements owned by this crate. Generated from the retired
//! TypeScript write literals with full-parity positional payloads. The axum
//! executor runs these in the caller-owned serializable unit.

use erpx_platform_shared_server::public::CompanyId;
use sqlx::{PgConnection, types::Json};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub scope: &'static str,
}

const STATEMENTS: &[NativeStatement] = &[
    NativeStatement {
        kind: "inventory_stmt_1",
        sql: r#"INSERT INTO inventory_order_reservations(id,order_line_id,warehouse_id,product_id,quantity_milli,expires_at,created_by,reason,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"#,
        bind_count: 9,
        scope: "holding",
    }, // commerce-facts.ts
    NativeStatement {
        kind: "inventory_stmt_2",
        sql: r#"UPDATE inventory_order_reservations SET released_milli=released_milli+$1,release_reason=$2 WHERE id=$3"#,
        bind_count: 3,
        scope: "holding",
    }, // commerce-facts.ts
    NativeStatement {
        kind: "inventory_stmt_3",
        sql: r#"INSERT INTO inventory_lot_balances(lot_id,warehouse_id,quantity_milli,value_minor) VALUES($1,$2,$3,$4) ON CONFLICT(lot_id,warehouse_id) DO UPDATE SET quantity_milli=inventory_lot_balances.quantity_milli+EXCLUDED.quantity_milli,value_minor=inventory_lot_balances.value_minor+EXCLUDED.value_minor,version=inventory_lot_balances.version+1"#,
        bind_count: 4,
        scope: "holding",
    }, // commerce-facts.ts
    NativeStatement {
        kind: "inventory_stmt_4",
        sql: r#"UPDATE inventory_lots SET status='active' WHERE id=$1"#,
        bind_count: 1,
        scope: "holding",
    }, // commerce-facts.ts
    NativeStatement {
        kind: "inventory_stmt_5",
        sql: r#"UPDATE inventory_lot_balances SET quantity_milli=quantity_milli-$1,value_minor=value_minor-$2,version=version+1 WHERE lot_id=$3 AND warehouse_id=$4"#,
        bind_count: 4,
        scope: "holding",
    }, // commerce-facts.ts
    NativeStatement {
        kind: "inventory_stmt_6",
        sql: r#"UPDATE inventory_lots SET status=CASE WHEN EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=$1 AND quantity_milli>0) THEN 'active' ELSE 'returned' END WHERE id=$2"#,
        bind_count: 2,
        scope: "holding",
    }, // commerce-facts.ts
    NativeStatement {
        kind: "inventory_stmt_7",
        sql: r#"INSERT INTO inventory_lot_moves(id,lot_id,warehouse_id,source_type,source_id,quantity_milli,value_minor,movement_date,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)"#,
        bind_count: 10,
        scope: "holding",
    }, // commerce-facts.ts
    NativeStatement {
        kind: "inventory_stmt_8",
        sql: r#"UPDATE inventory_order_reservations SET released_milli=quantity_milli-consumed_milli,release_reason='Source order cancelled' WHERE order_line_id IN (SELECT id FROM (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps","item_type" FROM commerce_order_lines) commerce_order_lines WHERE order_id=$1) AND quantity_milli>consumed_milli+released_milli"#,
        bind_count: 1,
        scope: "holding",
    }, // commerce-facts.ts (resolved commerce order-lines projection)
    NativeStatement {
        kind: "inventory_stmt_9",
        sql: r#"UPDATE commerce_stock SET quantity_milli=quantity_milli+$1,value_minor=value_minor+$2,version=version+1 WHERE warehouse_id=$3 AND product_id=$4"#,
        bind_count: 4,
        scope: "holding",
    }, // commerce-stock-owner-effects.ts
    NativeStatement {
        kind: "inventory_stmt_10",
        sql: r#"INSERT INTO commerce_stock(warehouse_id,product_id) VALUES($1,$2)"#,
        bind_count: 2,
        scope: "holding",
    }, // commerce-stock-owner-effects.ts
    NativeStatement {
        kind: "inventory_stmt_11",
        sql: r#"INSERT INTO commerce_stock_moves VALUES($1,$2,$3,$4,$5,$6,$7)"#,
        bind_count: 7,
        scope: "holding",
    }, // commerce-stock-owner-effects.ts
    NativeStatement {
        kind: "inventory_stmt_12",
        sql: r#"UPDATE commerce_stock SET quantity_milli=quantity_milli-$1,value_minor=value_minor-$2,version=version+1 WHERE warehouse_id=$3 AND product_id=$4"#,
        bind_count: 4,
        scope: "holding",
    }, // commerce-stock-owner-effects.ts
    NativeStatement {
        kind: "inventory_stmt_13",
        sql: r#"UPDATE commerce_stock SET quantity_milli=$1,value_minor=$2,version=version+1 WHERE warehouse_id=$3 AND product_id=$4"#,
        bind_count: 4,
        scope: "holding",
    }, // commerce-stock-owner-effects.ts
    NativeStatement {
        kind: "inventory_stmt_14",
        sql: r#"UPDATE commerce_stock SET value_minor=value_minor+$1,version=version+1 WHERE warehouse_id=$2 AND product_id=$3"#,
        bind_count: 3,
        scope: "holding",
    }, // commerce-stock-owner-effects.ts
    NativeStatement {
        kind: "inventory_stmt_15",
        sql: r#"INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES($1,$2,$3,$4,1) ON CONFLICT(warehouse_id,product_id) DO UPDATE SET quantity_milli=commerce_stock.quantity_milli+excluded.quantity_milli,value_minor=commerce_stock.value_minor+excluded.value_minor,version=commerce_stock.version+1"#,
        bind_count: 4,
        scope: "holding",
    }, // commerce-stock-owner-effects.ts
];

pub fn statement(kind: &str) -> Option<&'static NativeStatement> {
    STATEMENTS.iter().find(|s| s.kind == kind)
}

pub fn supported(kind: &str) -> bool {
    statement(kind).is_some()
}

/// Owner-owned read plans. A read statement carries no receipt/audit/outbox
/// ledger: the native route plans the exact SQL and the caller executes it on
/// its own already-open unit, so it observes uncommitted effects inside the
/// caller's serializable transaction. This is the native successor of the
/// retired TypeScript `readRecordSupplementDataRows2` SQL literal and mirrors
/// the Files/Commerce caller-unit read port.
pub const RD_LEDGER_SUPPLEMENT_ROWS: &str = "inventory_rd_ledger_supplement_rows";
const SQL_RD_LEDGER_SUPPLEMENT_ROWS: &str = "SELECT * FROM inventory_ledger WHERE warehouse_id=? AND product_id=? ORDER BY movement_date DESC,id DESC LIMIT 31 OFFSET ?";
const READ_LEDGER_SUPPLEMENT: NativeStatement = NativeStatement {
    kind: RD_LEDGER_SUPPLEMENT_ROWS,
    sql: SQL_RD_LEDGER_SUPPLEMENT_ROWS,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `readRecordSupplementDataRows` read.
/// Same owner statement, planned here and executed on the caller's unit.
pub const RD_LOT_BALANCE_SUPPLEMENT_ROWS: &str = "inventory_rd_lot_balance_supplement_rows";
const SQL_RD_LOT_BALANCE_SUPPLEMENT_ROWS: &str = r#"SELECT b.*,w.name warehouse_name FROM inventory_lot_balances b JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=b.warehouse_id WHERE b.lot_id=? AND w.company_id=? AND (?::text IS NULL OR w.branch_id=?) ORDER BY w.name LIMIT 31 OFFSET ?"#;
const READ_LOT_BALANCE_SUPPLEMENT: NativeStatement = NativeStatement {
    kind: RD_LOT_BALANCE_SUPPLEMENT_ROWS,
    sql: SQL_RD_LOT_BALANCE_SUPPLEMENT_ROWS,
    bind_count: 5,
    scope: "holding",
};

/// Native successor of the TypeScript `readRecordSupplementDataRow` ledger
/// snapshot read. Projections are inlined exactly as the retired owner literal
/// resolved them; the bridge executes this on the caller's unit.
pub const RD_LEDGER_SUPPLEMENT_ROW: &str = "inventory_rd_ledger_supplement_row";
const SQL_RD_LEDGER_SUPPLEMENT_ROW: &str = r#"SELECT m.*,p.sku,p.name,p.unit,w.name warehouse_name,c.base_currency currency FROM inventory_ledger m JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=m.product_id JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=m.warehouse_id LEFT JOIN (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) s ON s.company_id=w.company_id LEFT JOIN (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c ON c.id=s.chart_id WHERE m.id=? AND w.company_id=? AND (?::text IS NULL OR w.branch_id=?)"#;
const READ_LEDGER_SUPPLEMENT_ROW: NativeStatement = NativeStatement {
    kind: RD_LEDGER_SUPPLEMENT_ROW,
    sql: SQL_RD_LEDGER_SUPPLEMENT_ROW,
    bind_count: 4,
    scope: "holding",
};

/// Native successor of the TypeScript `readRecordSupplementDataRow2` lot
/// snapshot read (EXISTS-scoped to an authorized lot balance).
pub const RD_LOT_SUPPLEMENT_ROW: &str = "inventory_rd_lot_supplement_row";
const SQL_RD_LOT_SUPPLEMENT_ROW: &str = r#"SELECT l.*,p.sku,p.name,p.unit FROM inventory_lots l JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=l.product_id WHERE l.id=? AND l.company_id=? AND EXISTS(SELECT 1 FROM inventory_lot_balances b JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=b.warehouse_id WHERE b.lot_id=l.id AND w.company_id=? AND (?::text IS NULL OR w.branch_id=?))"#;
const READ_LOT_SUPPLEMENT_ROW: NativeStatement = NativeStatement {
    kind: RD_LOT_SUPPLEMENT_ROW,
    sql: SQL_RD_LOT_SUPPLEMENT_ROW,
    bind_count: 5,
    scope: "holding",
};

/// Native successor of the TypeScript `readRecordSupplementDataRow3` stock
/// snapshot read (reserved/quarantined facts computed on the caller's unit).
pub const RD_STOCK_SUPPLEMENT_ROW: &str = "inventory_rd_stock_supplement_row";
const SQL_RD_STOCK_SUPPLEMENT_ROW: &str = r#"SELECT s.*,p.sku,p.name,p.unit,w.name warehouse_name, COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0) reserved_milli, inventory_quarantined_quantity(s.warehouse_id,s.product_id) quarantined_milli FROM commerce_stock s JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=s.product_id JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id WHERE s.product_id=? AND s.warehouse_id=? AND w.company_id=? AND (?::text IS NULL OR w.branch_id=?)"#;
const READ_STOCK_SUPPLEMENT_ROW: NativeStatement = NativeStatement {
    kind: RD_STOCK_SUPPLEMENT_ROW,
    sql: SQL_RD_STOCK_SUPPLEMENT_ROW,
    bind_count: 5,
    scope: "holding",
};

/// Native successor of the TypeScript document-posting preview `stockCount`
/// single-row read. The owner plans this literal and the caller executes it on
/// its own already-open unit; this crate carries no TypeScript SQL for it.
pub const RD_STOCK_COUNT_ROW: &str = "inventory_rd_stock_count_row";
const SQL_RD_STOCK_COUNT_ROW: &str = "SELECT * FROM inventory_counts WHERE company_id=? AND id=?";
const READ_STOCK_COUNT_ROW: NativeStatement = NativeStatement {
    kind: RD_STOCK_COUNT_ROW,
    sql: SQL_RD_STOCK_COUNT_ROW,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript count-purchase source point read. The
/// owner plans the byte-identical statement and the caller executes it on its
/// own already-open unit with the same four scoped binds.
pub const RD_COUNT_SOURCE_ROW: &str = "inventory_rd_count_source_row";
const SQL_RD_COUNT_SOURCE_ROW: &str = "SELECT id,company_id,branch_id,warehouse_id FROM inventory_counts WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)";
const READ_COUNT_SOURCE_ROW: NativeStatement = NativeStatement {
    kind: RD_COUNT_SOURCE_ROW,
    sql: SQL_RD_COUNT_SOURCE_ROW,
    bind_count: 4,
    scope: "holding",
};

/// Native successor of the TypeScript service physical-count source probe.
/// The owner plans the byte-identical statement and the caller executes it on
/// its own already-open unit with the same two scoped binds.
pub const RD_SERVICE_INITIAL_COUNT_ROW: &str = "inventory_rd_service_initial_count_row";
const SQL_RD_SERVICE_INITIAL_COUNT_ROW: &str =
    "SELECT 1 FROM inventory_service_initial_physical_sources WHERE count_id=? AND company_id=?";
const READ_SERVICE_INITIAL_COUNT_ROW: NativeStatement = NativeStatement {
    kind: RD_SERVICE_INITIAL_COUNT_ROW,
    sql: SQL_RD_SERVICE_INITIAL_COUNT_ROW,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript canonical count-status point read. The
/// owner plans the byte-identical statement and the caller executes it on its
/// own already-open unit with the same two scoped binds.
pub const RD_COUNT_STATUS: &str = "inventory_rd_count_status";
const SQL_RD_COUNT_STATUS: &str = "SELECT status FROM inventory_counts WHERE id=? AND company_id=?";
const READ_COUNT_STATUS: NativeStatement = NativeStatement {
    kind: RD_COUNT_STATUS,
    sql: SQL_RD_COUNT_STATUS,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript service-count persisted marker probe.
/// Read-only and byte-identical: the caller runs it on its already-open unit
/// with the same two binds, so the shared command ledger is observed in-unit.
pub const RD_SERVICE_COUNT_PERSISTED: &str = "inventory_rd_service_count_persisted";
const SQL_RD_SERVICE_COUNT_PERSISTED: &str = "SELECT EXISTS(SELECT 1 FROM command_receipts r WHERE r.operation='inventory.count.create' AND r.record_id=? AND (r.result_json IS NULL OR jsonb_typeof(r.result_json::jsonb)<>'object' OR jsonb_exists(r.result_json::jsonb,'_serviceInitialPhysicalStockCount'))) OR EXISTS(SELECT 1 FROM inventory_service_initial_physical_sources WHERE count_id=?) AS marked";
const READ_SERVICE_COUNT_PERSISTED: NativeStatement = NativeStatement {
    kind: RD_SERVICE_COUNT_PERSISTED,
    sql: SQL_RD_SERVICE_COUNT_PERSISTED,
    bind_count: 2,
    scope: "holding",
};

/// Native successors of the canonical command-receipt replay probes. Both are
/// byte-identical point reads; the caller executes them on its own Holding unit
/// with the same binds and takes row presence as the replay decision.
pub const RD_PURCHASE_REPLAY: &str = "inventory_rd_purchase_replay";
const SQL_RD_PURCHASE_REPLAY: &str = "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
const READ_PURCHASE_REPLAY: NativeStatement = NativeStatement {
    kind: RD_PURCHASE_REPLAY,
    sql: SQL_RD_PURCHASE_REPLAY,
    bind_count: 5,
    scope: "holding",
};

pub const RD_COMMAND_REPLAY: &str = "inventory_rd_command_replay";
const SQL_RD_COMMAND_REPLAY: &str = "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
const READ_COMMAND_REPLAY: NativeStatement = NativeStatement {
    kind: RD_COMMAND_REPLAY,
    sql: SQL_RD_COMMAND_REPLAY,
    bind_count: 4,
    scope: "holding",
};

/// Native successors of the two scoped-field point reads retired with the r33
/// helper: lot-balance version and transfer status. Both are byte-identical,
/// parameterized reads executed on the caller's already-open Holding unit.
pub const RD_LOT_BALANCE_VERSION: &str = "inventory_rd_lot_balance_version";
const SQL_RD_LOT_BALANCE_VERSION: &str =
    "SELECT version FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=?";
const READ_LOT_BALANCE_VERSION: NativeStatement = NativeStatement {
    kind: RD_LOT_BALANCE_VERSION,
    sql: SQL_RD_LOT_BALANCE_VERSION,
    bind_count: 2,
    scope: "holding",
};

pub const RD_TRANSFER_STATUS: &str = "inventory_rd_transfer_status";
const SQL_RD_TRANSFER_STATUS: &str =
    "SELECT status FROM inventory_transfers WHERE id=? AND company_id=?";
const READ_TRANSFER_STATUS: NativeStatement = NativeStatement {
    kind: RD_TRANSFER_STATUS,
    sql: SQL_RD_TRANSFER_STATUS,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript document-posting preview `stockDeltas`
/// array read. The owner plans this literal and the caller executes it on its
/// own already-open unit; this crate carries no TypeScript SQL for it.
pub const RD_STOCK_COUNT_DELTAS: &str = "inventory_rd_stock_count_deltas";
const SQL_RD_STOCK_COUNT_DELTAS: &str = "SELECT counted_value_minor-snapshot_value_minor delta FROM inventory_count_lines WHERE count_id=?";
const READ_STOCK_COUNT_DELTAS: NativeStatement = NativeStatement {
    kind: RD_STOCK_COUNT_DELTAS,
    sql: SQL_RD_STOCK_COUNT_DELTAS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `pos-core-facts` active-reservation
/// total read. Owner-local: the statement touches only Inventory's own table
/// and the caller executes it on its already-open unit with the same binds.
pub const RD_ACTIVE_RESERVATIONS_TOTAL: &str = "inventory_rd_active_reservations_total";
const SQL_RD_ACTIVE_RESERVATIONS_TOTAL: &str = "SELECT COALESCE(SUM(quantity_milli),0) n FROM inventory_active_reservations WHERE warehouse_id=? AND product_id=?";
const READ_ACTIVE_RESERVATIONS_TOTAL: NativeStatement = NativeStatement {
    kind: RD_ACTIVE_RESERVATIONS_TOTAL,
    sql: SQL_RD_ACTIVE_RESERVATIONS_TOTAL,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `pos-core-facts` ledger movement read.
/// Owner-local and planned here; the caller runs it on its own unit and takes
/// the first row, exactly as the retired `.first()` literal did.
pub const RD_LEDGER_MOVEMENT_AFTER: &str = "inventory_rd_ledger_movement_after";
const SQL_RD_LEDGER_MOVEMENT_AFTER: &str = "SELECT id FROM inventory_ledger WHERE warehouse_id=? AND product_id=? AND movement_date>? LIMIT 1";
const READ_LEDGER_MOVEMENT_AFTER: NativeStatement = NativeStatement {
    kind: RD_LEDGER_MOVEMENT_AFTER,
    sql: SQL_RD_LEDGER_MOVEMENT_AFTER,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `attachments-operational-facts`
/// `readInventoryTransfers1` read. Owner-local: the statement touches only
/// Inventory's own `inventory_transfers` table and the caller executes it on
/// its already-open unit with the same binds, taking the first row.
pub const RD_ATTACHMENT_OPERATIONAL_TRANSFER: &str = "inventory_rd_attachment_operational_transfer";
const SQL_RD_ATTACHMENT_OPERATIONAL_TRANSFER: &str = "SELECT company_id,source_branch_id,target_branch_id,NULL::text department_id,version,status,created_by,prepared_by,delivery_mode FROM inventory_transfers WHERE id=? AND company_id=?";
const READ_ATTACHMENT_OPERATIONAL_TRANSFER: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_OPERATIONAL_TRANSFER,
    sql: SQL_RD_ATTACHMENT_OPERATIONAL_TRANSFER,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `attachments-policy-facts` `readTransit`
/// read. Owner-local: the statement touches only Inventory's own
/// `inventory_transit` table and the caller executes it on its already-open
/// unit with the same binds, taking the first row.
pub const RD_TRANSIT_ATTACHMENT_DESCRIPTOR: &str = "inventory_rd_transit_attachment_descriptor";
const SQL_RD_TRANSIT_ATTACHMENT_DESCRIPTOR: &str = "SELECT company_id,source_branch_id,target_branch_id,version FROM inventory_transit WHERE id=? AND company_id=?";
const READ_TRANSIT_ATTACHMENT_DESCRIPTOR: NativeStatement = NativeStatement {
    kind: RD_TRANSIT_ATTACHMENT_DESCRIPTOR,
    sql: SQL_RD_TRANSIT_ATTACHMENT_DESCRIPTOR,
    bind_count: 2,
    scope: "holding",
};

/// Native successors of the TypeScript `attachments-policy-facts`
/// `readDescriptor` read. The retired adapter interpolated a per-target-type
/// descriptor (table, branch column, version column, NULL department, empty
/// extra); every descriptor in use resolves to one of these five owner-local
/// fixed statements. The caller executes on its own unit and takes the first
/// row, exactly as the retired `.first()` literal did.
pub const RD_ATTACHMENT_DESCRIPTOR_LANDED_COST: &str =
    "inventory_rd_attachment_descriptor_landed_cost";
const SQL_RD_ATTACHMENT_DESCRIPTOR_LANDED_COST: &str = "SELECT company_id,branch_id AS branch_id,NULL AS department_id,version AS version FROM inventory_landed_costs WHERE id=? AND company_id=?";
const READ_ATTACHMENT_DESCRIPTOR_LANDED_COST: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_DESCRIPTOR_LANDED_COST,
    sql: SQL_RD_ATTACHMENT_DESCRIPTOR_LANDED_COST,
    bind_count: 2,
    scope: "holding",
};

pub const RD_ATTACHMENT_DESCRIPTOR_STOCK_COUNT: &str =
    "inventory_rd_attachment_descriptor_stock_count";
const SQL_RD_ATTACHMENT_DESCRIPTOR_STOCK_COUNT: &str = "SELECT company_id,branch_id AS branch_id,NULL AS department_id,version AS version FROM inventory_counts WHERE id=? AND company_id=?";
const READ_ATTACHMENT_DESCRIPTOR_STOCK_COUNT: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_DESCRIPTOR_STOCK_COUNT,
    sql: SQL_RD_ATTACHMENT_DESCRIPTOR_STOCK_COUNT,
    bind_count: 2,
    scope: "holding",
};

pub const RD_ATTACHMENT_DESCRIPTOR_TRANSFER: &str = "inventory_rd_attachment_descriptor_transfer";
const SQL_RD_ATTACHMENT_DESCRIPTOR_TRANSFER: &str = "SELECT company_id,source_branch_id AS branch_id,NULL AS department_id,version AS version FROM inventory_transfers WHERE id=? AND company_id=?";
const READ_ATTACHMENT_DESCRIPTOR_TRANSFER: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_DESCRIPTOR_TRANSFER,
    sql: SQL_RD_ATTACHMENT_DESCRIPTOR_TRANSFER,
    bind_count: 2,
    scope: "holding",
};

pub const RD_ATTACHMENT_DESCRIPTOR_TRANSIT: &str = "inventory_rd_attachment_descriptor_transit";
const SQL_RD_ATTACHMENT_DESCRIPTOR_TRANSIT: &str = "SELECT company_id,source_branch_id AS branch_id,NULL AS department_id,version AS version FROM inventory_transit WHERE id=? AND company_id=?";
const READ_ATTACHMENT_DESCRIPTOR_TRANSIT: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_DESCRIPTOR_TRANSIT,
    sql: SQL_RD_ATTACHMENT_DESCRIPTOR_TRANSIT,
    bind_count: 2,
    scope: "holding",
};

pub const RD_ATTACHMENT_DESCRIPTOR_LOT: &str = "inventory_rd_attachment_descriptor_lot";
const SQL_RD_ATTACHMENT_DESCRIPTOR_LOT: &str = "SELECT company_id,NULL AS branch_id,NULL AS department_id,version AS version FROM inventory_lots WHERE id=? AND company_id=?";
const READ_ATTACHMENT_DESCRIPTOR_LOT: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_DESCRIPTOR_LOT,
    sql: SQL_RD_ATTACHMENT_DESCRIPTOR_LOT,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `commerce-attachment-sources`
/// `commerceAttachmentStockSourceImage` read. Owner-local: it aggregates only
/// Inventory's own reservation, allocation, lot and lot-balance tables, and the
/// caller executes it on its already-open unit with the same four binds.
pub const RD_COMMERCE_ATTACHMENT_STOCK_IMAGE: &str = "inventory_rd_commerce_attachment_stock_image";
macro_rules! commerce_attachment_stock_image_sql {
    ($fulfillment_lines:literal, $company:literal, $lot_ids:literal, $order_lines:literal) => {
        concat!(
            "WITH allocations AS MATERIALIZED(SELECT a.* FROM inventory_fulfillment_lot_allocations a WHERE a.fulfillment_line_id IN(SELECT jsonb_array_elements_text(",
            $fulfillment_lines,
            "::jsonb))),lots AS MATERIALIZED(SELECT l.* FROM inventory_lots l WHERE l.company_id=",
            $company,
            " AND(l.id IN(SELECT lot_id FROM allocations) OR l.id IN(SELECT jsonb_array_elements_text(",
            $lot_ids,
            "::jsonb))))\n SELECT jsonb_build_object('reservations',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM inventory_order_reservations r WHERE r.order_line_id IN(SELECT jsonb_array_elements_text(",
            $order_lines,
            "::jsonb))),'allocations',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM allocations a),'lots',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM lots l),'balances',(SELECT jsonb_agg(to_jsonb(b) ORDER BY b.lot_id,b.warehouse_id) FROM inventory_lot_balances b JOIN lots l ON l.id=b.lot_id))::text image"
        )
    };
}
const SQL_RD_COMMERCE_ATTACHMENT_STOCK_IMAGE: &str =
    commerce_attachment_stock_image_sql!("?", "?", "?", "?");
const READ_COMMERCE_ATTACHMENT_STOCK_IMAGE: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_ATTACHMENT_STOCK_IMAGE,
    sql: SQL_RD_COMMERCE_ATTACHMENT_STOCK_IMAGE,
    bind_count: 4,
    scope: "holding",
};

/// Read the Inventory portion of the Commerce attachment witness under the
/// caller's source leases. The original Commerce owner supplies the line IDs.
pub async fn read_commerce_attachment_stock_source_image(
    connection: &mut PgConnection,
    company_id: &CompanyId,
    order_line_ids: &[String],
    fulfillment_line_ids: &[String],
    lot_ids: &[String],
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(commerce_attachment_stock_image_sql!("$1", "$2", "$3", "$4"))
        .bind(Json(fulfillment_line_ids))
        .bind(company_id.as_str())
        .bind(Json(lot_ids))
        .bind(Json(order_line_ids))
        .fetch_optional(connection)
        .await
}

/// Native successor of the TypeScript `commerce-facts` `readInventoryInTransit1`
/// read. Owner-local: it aggregates only Inventory's own `inventory_in_transit`
/// table and the caller executes it on its already-open unit with the same four
/// binds, returning the full `SqlResult` array like the retired `.all()`.
pub const RD_IN_TRANSIT_CURRENCY_TOTALS: &str = "inventory_rd_in_transit_currency_totals";
const SQL_RD_IN_TRANSIT_CURRENCY_TOTALS: &str = "SELECT currency,count(*) line_count,SUM(value_minor) value_minor FROM inventory_in_transit WHERE company_id=? AND quantity_milli>0 AND (?::text IS NULL OR source_branch_id=? OR target_branch_id=?) GROUP BY currency ORDER BY currency";
const READ_IN_TRANSIT_CURRENCY_TOTALS: NativeStatement = NativeStatement {
    kind: RD_IN_TRANSIT_CURRENCY_TOTALS,
    sql: SQL_RD_IN_TRANSIT_CURRENCY_TOTALS,
    bind_count: 4,
    scope: "holding",
};

/// Native successor of the TypeScript `commerce-facts`
/// `readInventoryFulfillmentLotAllocations1` read. Owner-local: it touches only
/// Inventory's own allocation and lot tables, and the caller executes it on its
/// already-open unit with the same two binds (so it observes uncommitted
/// effects in a fulfillment write flow).
pub const RD_FULFILLMENT_LOT_ALLOCATION: &str = "inventory_rd_fulfillment_lot_allocation";
const SQL_RD_FULFILLMENT_LOT_ALLOCATION: &str = "SELECT a.*,l.tracking_mode FROM inventory_fulfillment_lot_allocations a JOIN inventory_lots l ON l.id=a.lot_id WHERE a.fulfillment_line_id=? AND a.lot_id=?";
const READ_FULFILLMENT_LOT_ALLOCATION: NativeStatement = NativeStatement {
    kind: RD_FULFILLMENT_LOT_ALLOCATION,
    sql: SQL_RD_FULFILLMENT_LOT_ALLOCATION,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `commerce-facts`
/// `readInventoryOrderReservations2` read. Owner-local: it touches only
/// Inventory's own `inventory_order_reservations` table and the caller executes
/// it on its already-open unit with the same single order-line bind, returning
/// the full `SqlResult` array like the retired `.all()`.
pub const RD_ORDER_RESERVATIONS_BY_LINE: &str = "inventory_rd_order_reservations_by_line";
const SQL_RD_ORDER_RESERVATIONS_BY_LINE: &str = "SELECT * FROM inventory_order_reservations WHERE order_line_id=? AND quantity_milli>consumed_milli+released_milli AND expires_at>floor(extract(epoch FROM statement_timestamp())*1000)::bigint ORDER BY created_at,id";
const READ_ORDER_RESERVATIONS_BY_LINE: NativeStatement = NativeStatement {
    kind: RD_ORDER_RESERVATIONS_BY_LINE,
    sql: SQL_RD_ORDER_RESERVATIONS_BY_LINE,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `commerce-facts`
/// `readInventoryLotBalances1` read. Owner-local: it touches only Inventory's
/// own `inventory_lot_balances` table and the caller executes it on its
/// already-open unit with the same two binds, taking the first row like the
/// retired `.first()`.
pub const RD_LOT_BALANCE_BY_LOT_WAREHOUSE: &str = "inventory_rd_lot_balance_by_lot_warehouse";
const SQL_RD_LOT_BALANCE_BY_LOT_WAREHOUSE: &str =
    "SELECT * FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=?";
const READ_LOT_BALANCE_BY_LOT_WAREHOUSE: NativeStatement = NativeStatement {
    kind: RD_LOT_BALANCE_BY_LOT_WAREHOUSE,
    sql: SQL_RD_LOT_BALANCE_BY_LOT_WAREHOUSE,
    bind_count: 2,
    scope: "holding",
};

/// Native successors of the TypeScript `inventory-transit` fixed reads. Each
/// plan is the exact statement the retired TypeScript adapter bound on the
/// inventory owner's own tables; the caller executes it on its already-open
/// unit with the same binds and the same `.all()`/`.first()` result shape.
/// Authorization stays in the preceding `requireTransferPurchasedRead`.
pub const RD_TRANSIT_EVENTS_WITH_RESOLUTION: &str = "inventory_rd_transit_events_with_resolution";
const SQL_RD_TRANSIT_EVENTS_WITH_RESOLUTION: &str = "SELECT e.*,(SELECT r.kind FROM inventory_transit_events r WHERE r.proposal_id=e.id) resolution FROM inventory_transit_events e WHERE e.transit_id=? ORDER BY e.created_at,e.id";
const READ_TRANSIT_EVENTS_WITH_RESOLUTION: NativeStatement = NativeStatement {
    kind: RD_TRANSIT_EVENTS_WITH_RESOLUTION,
    sql: SQL_RD_TRANSIT_EVENTS_WITH_RESOLUTION,
    bind_count: 1,
    scope: "holding",
};

pub const RD_POSTED_TRANSIT_TRANSFER: &str = "inventory_rd_posted_transit_transfer";
const SQL_RD_POSTED_TRANSIT_TRANSFER: &str = "SELECT id,version FROM inventory_transfers WHERE id=? AND company_id=? AND status='posted' AND delivery_mode='transit'";
const READ_POSTED_TRANSIT_TRANSFER: NativeStatement = NativeStatement {
    kind: RD_POSTED_TRANSIT_TRANSFER,
    sql: SQL_RD_POSTED_TRANSIT_TRANSFER,
    bind_count: 2,
    scope: "holding",
};

pub const RD_TRANSFER_BY_ID: &str = "inventory_rd_transfer_by_id";
const SQL_RD_TRANSFER_BY_ID: &str = "SELECT * FROM inventory_transfers WHERE id=?";
const READ_TRANSFER_BY_ID: NativeStatement = NativeStatement {
    kind: RD_TRANSFER_BY_ID,
    sql: SQL_RD_TRANSFER_BY_ID,
    bind_count: 1,
    scope: "holding",
};

pub const RD_TRANSIT_DISPATCH_LINES: &str = "inventory_rd_transit_dispatch_lines";
const SQL_RD_TRANSIT_DISPATCH_LINES: &str = "SELECT l.*,s.source_version,s.source_quantity_milli,s.source_value_minor,s.product_version FROM inventory_transit_lines l JOIN inventory_transfer_lines s ON s.id=l.source_line_id WHERE l.transit_id=? ORDER BY l.id";
const READ_TRANSIT_DISPATCH_LINES: NativeStatement = NativeStatement {
    kind: RD_TRANSIT_DISPATCH_LINES,
    sql: SQL_RD_TRANSIT_DISPATCH_LINES,
    bind_count: 1,
    scope: "holding",
};

/// Native successors of the TypeScript `inventory-landed-costs` `landedCostDetail`
/// line, child-lot and event reads. Each plan is the exact statement the retired
/// TypeScript adapter bound on the inventory owner's own tables; the caller
/// executes it on its already-open unit with the same single landed-cost bind
/// and the same `.all()` result shape. Authorization stays in the preceding
/// `requireLandedCostPurchasedRead` gate.
pub const RD_LANDED_COST_DETAIL_LINES: &str = "inventory_rd_landed_cost_detail_lines";
const SQL_RD_LANDED_COST_DETAIL_LINES: &str = "SELECT l.*,p.sku,p.name,p.unit,p.tracking_mode FROM inventory_landed_cost_lines l JOIN commerce_products p ON p.id=l.product_id WHERE l.landed_cost_id=? ORDER BY l.ordinal";
const READ_LANDED_COST_DETAIL_LINES: NativeStatement = NativeStatement {
    kind: RD_LANDED_COST_DETAIL_LINES,
    sql: SQL_RD_LANDED_COST_DETAIL_LINES,
    bind_count: 1,
    scope: "holding",
};

pub const RD_LANDED_COST_DETAIL_LOTS: &str = "inventory_rd_landed_cost_detail_lots";
const SQL_RD_LANDED_COST_DETAIL_LOTS: &str = "SELECT x.*,l.lot_code,l.serial_number FROM inventory_landed_cost_lots x JOIN inventory_lots l ON l.id=x.lot_id JOIN inventory_landed_cost_lines line ON line.id=x.landed_cost_line_id WHERE line.landed_cost_id=? ORDER BY line.ordinal,x.id";
const READ_LANDED_COST_DETAIL_LOTS: NativeStatement = NativeStatement {
    kind: RD_LANDED_COST_DETAIL_LOTS,
    sql: SQL_RD_LANDED_COST_DETAIL_LOTS,
    bind_count: 1,
    scope: "holding",
};

pub const RD_LANDED_COST_DETAIL_EVENTS: &str = "inventory_rd_landed_cost_detail_events";
const SQL_RD_LANDED_COST_DETAIL_EVENTS: &str =
    "SELECT * FROM inventory_landed_cost_events WHERE landed_cost_id=? ORDER BY created_at,id";
const READ_LANDED_COST_DETAIL_EVENTS: NativeStatement = NativeStatement {
    kind: RD_LANDED_COST_DETAIL_EVENTS,
    sql: SQL_RD_LANDED_COST_DETAIL_EVENTS,
    bind_count: 1,
    scope: "holding",
};

/// Native successors of the TypeScript `inventory-transit` detail-lot child
/// reads. Each plan is the exact statement the retired TypeScript adapter bound
/// on the inventory owner's own tables, with the caller-unit bind intact and
/// the same `.all()` result shape. Authorization stays in the preceding
/// `requireTransferPurchasedRead` gate.
pub const RD_TRANSIT_DETAIL_LOTS: &str = "inventory_rd_transit_detail_lots";
const SQL_RD_TRANSIT_DETAIL_LOTS: &str = "SELECT tl.*,l.lot_code,l.serial_number,l.expiry_date,COALESCE((SELECT SUM(le.quantity_milli) FROM inventory_transit_lot_events le JOIN inventory_transit_events e ON e.id=le.event_id WHERE le.transit_lot_id=tl.id AND e.kind='loss_requested' AND NOT EXISTS(SELECT 1 FROM inventory_transit_events r WHERE r.proposal_id=e.id)),0) pending_loss_milli FROM inventory_transit_lots tl JOIN inventory_lots l ON l.id=tl.lot_id JOIN inventory_transit_lines line ON line.id=tl.transit_line_id WHERE line.transit_id=? ORDER BY line.id,l.expiry_date NULLS LAST,l.id";
const READ_TRANSIT_DETAIL_LOTS: NativeStatement = NativeStatement {
    kind: RD_TRANSIT_DETAIL_LOTS,
    sql: SQL_RD_TRANSIT_DETAIL_LOTS,
    bind_count: 1,
    scope: "holding",
};

pub const RD_SELECTABLE_TRANSIT_LOTS: &str = "inventory_rd_selectable_transit_lots";
const SQL_RD_SELECTABLE_TRANSIT_LOTS: &str = "SELECT tl.*,COALESCE((SELECT SUM(le.quantity_milli) FROM inventory_transit_lot_events le JOIN inventory_transit_events e ON e.id=le.event_id WHERE le.transit_lot_id=tl.id AND e.kind='loss_requested' AND NOT EXISTS(SELECT 1 FROM inventory_transit_events r WHERE r.proposal_id=e.id)),0) pending_loss_milli FROM inventory_transit_lots tl WHERE tl.transit_line_id=? ORDER BY tl.id";
const READ_SELECTABLE_TRANSIT_LOTS: NativeStatement = NativeStatement {
    kind: RD_SELECTABLE_TRANSIT_LOTS,
    sql: SQL_RD_SELECTABLE_TRANSIT_LOTS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `pos-startup-sources` posting-state
/// read. Owner-local: the statement touches only Inventory's own
/// `inventory_counts` table and the caller executes it on its already-open
/// unit with the same two binds, taking `economics`/`image` exactly as the
/// retired `.first()` literal did.
pub const RD_POS_STARTUP_INVENTORY_STATE: &str = "inventory_rd_pos_startup_inventory_state";
const SQL_RD_POS_STARTUP_INVENTORY_STATE: &str = "SELECT EXISTS(SELECT 1 FROM inventory_counts WHERE company_id=? AND status='posted') economics,COALESCE((SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM inventory_counts c WHERE c.company_id=?),'[]'::jsonb)::text image";
const READ_POS_STARTUP_INVENTORY_STATE: NativeStatement = NativeStatement {
    kind: RD_POS_STARTUP_INVENTORY_STATE,
    sql: SQL_RD_POS_STARTUP_INVENTORY_STATE,
    bind_count: 2,
    scope: "holding",
};

/// Native successors of the TypeScript `workflow-document-sources` read family.
/// Owner-local: each plan touches only Inventory's own `inventory_counts` or
/// `inventory_transfers` table and the caller executes it on its already-open
/// unit with the same binds (single-row `.first()` or full `.all()` result),
/// exactly as the retired TypeScript literals did.
pub const RD_WORKFLOW_DOCUMENT_STOCK_COUNT: &str = "inventory_rd_workflow_document_stock_count";
const SQL_RD_WORKFLOW_DOCUMENT_STOCK_COUNT: &str =
    "SELECT * FROM inventory_counts WHERE company_id=? AND id=?";
const READ_WORKFLOW_DOCUMENT_STOCK_COUNT: NativeStatement = NativeStatement {
    kind: RD_WORKFLOW_DOCUMENT_STOCK_COUNT,
    sql: SQL_RD_WORKFLOW_DOCUMENT_STOCK_COUNT,
    bind_count: 2,
    scope: "holding",
};

pub const RD_WORKFLOW_DOCUMENT_TRANSFER: &str = "inventory_rd_workflow_document_transfer";
const SQL_RD_WORKFLOW_DOCUMENT_TRANSFER: &str =
    "SELECT * FROM inventory_transfers WHERE company_id=? AND id=?";
const READ_WORKFLOW_DOCUMENT_TRANSFER: NativeStatement = NativeStatement {
    kind: RD_WORKFLOW_DOCUMENT_TRANSFER,
    sql: SQL_RD_WORKFLOW_DOCUMENT_TRANSFER,
    bind_count: 2,
    scope: "holding",
};

pub const RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT: &str =
    "inventory_rd_workflow_document_page_stock_count";
const SQL_RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT: &str =
    "SELECT * FROM inventory_counts WHERE company_id=? AND id>? ORDER BY id LIMIT 100";
const READ_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT: NativeStatement = NativeStatement {
    kind: RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT,
    sql: SQL_RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT,
    bind_count: 2,
    scope: "holding",
};

pub const RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER: &str = "inventory_rd_workflow_document_page_transfer";
const SQL_RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER: &str =
    "SELECT * FROM inventory_transfers WHERE company_id=? AND id>? ORDER BY id LIMIT 100";
const READ_WORKFLOW_DOCUMENT_PAGE_TRANSFER: NativeStatement = NativeStatement {
    kind: RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER,
    sql: SQL_RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER,
    bind_count: 2,
    scope: "holding",
};

/// Native successors of the `count-attachment-purchases` and `attachment-read-sources`
/// caller-unit point reads. The owner plans each byte-identical owner SELECT and the
/// caller executes it on its already-open Holding unit with the same binds.
macro_rules! count_attachment_image_sql {
    () => {
        r#"SELECT jsonb_build_object('count',to_jsonb(count_file_source)-'version'-'updated_at','lines',COALESCE((SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM inventory_count_lines l WHERE l.count_id=count_file_source.id),'[]'::jsonb),'lots',COALESCE((SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id) FROM inventory_count_lot_lines lot JOIN inventory_count_lines l ON l.id=lot.count_line_id WHERE l.count_id=count_file_source.id),'[]'::jsonb))::text image FROM inventory_counts count_file_source WHERE id=? AND company_id=?"#
    };
}
pub const RD_COUNT_ATTACHMENT_IMAGE: &str = "inventory_rd_count_attachment_image";
const SQL_RD_COUNT_ATTACHMENT_IMAGE: &str = count_attachment_image_sql!();
const READ_COUNT_ATTACHMENT_IMAGE: NativeStatement = NativeStatement {
    kind: RD_COUNT_ATTACHMENT_IMAGE,
    sql: SQL_RD_COUNT_ATTACHMENT_IMAGE,
    bind_count: 2,
    scope: "holding",
};

/// The Quality disposal projection is the byte-identical source of both the
/// count-attachment witness and the attachment-read witness; only the outer
/// column alias and the customer-return predicate differ.
macro_rules! quality_disposal_count_rows_sql {
    () => {
        r#"SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,c.quality_hold_id,source.kind,source.stock_capability,source.finance_capability,source.witness source_witness,receipt.command_id source_command_id
 FROM inventory_counts c JOIN inventory_quality_holds h ON h.id=c.quality_hold_id AND h.company_id=c.company_id AND h.branch_id=c.branch_id AND h.warehouse_id=c.warehouse_id
 JOIN inventory_quality_disposition_events e ON e.hold_id=h.id AND e.count_id=c.id AND e.action='request' AND e.actor_id=c.created_by
 JOIN command_receipts receipt ON receipt.operation='quality.hold.disposition.scrap' AND receipt.record_id=h.id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id AND receipt.result_json::jsonb->>'countId'=c.id AND e.id='quality-disposition-'||receipt.command_id AND c.id='quality-scrap-'||receipt.command_id
 JOIN (WITH RECURSIVE lineage AS (
 SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds
 UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
 JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
 JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
 WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)
 SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,
 COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,
 CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,
 jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness
 FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id
 LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) source ON source.id=h.id AND source.company_id=h.company_id
 WHERE c.created_by=c.prepared_by AND EXISTS(SELECT 1 FROM inventory_count_lines line WHERE line.count_id=c.id AND line.product_id=h.product_id AND line.snapshot_quantity_milli>line.counted_quantity_milli)
 AND NOT EXISTS(SELECT 1 FROM inventory_count_lines line WHERE line.count_id=c.id AND line.product_id<>h.product_id)
 AND (c.status IN ('rejected','cancelled') OR (h.disposition_count_id=c.id AND h.disposition_kind='scrap' AND h.disposition_quantity_milli>0 AND h.last_result='fail' AND h.status IN ('disposition_pending','disposed')))"#
    };
}
macro_rules! count_attachment_quality_image_sql {
    () => {
        concat!(
            "SELECT to_jsonb(disposal)::text image FROM (",
            quality_disposal_count_rows_sql!(),
            ") disposal WHERE id=? AND company_id=? AND kind='customer-return'"
        )
    };
}
pub const RD_COUNT_ATTACHMENT_QUALITY_IMAGE: &str = "inventory_rd_count_attachment_quality_image";
const SQL_RD_COUNT_ATTACHMENT_QUALITY_IMAGE: &str = count_attachment_quality_image_sql!();
const READ_COUNT_ATTACHMENT_QUALITY_IMAGE: NativeStatement = NativeStatement {
    kind: RD_COUNT_ATTACHMENT_QUALITY_IMAGE,
    sql: SQL_RD_COUNT_ATTACHMENT_QUALITY_IMAGE,
    bind_count: 2,
    scope: "holding",
};

macro_rules! attachment_quality_image_sql {
    () => {
        concat!(
            "SELECT to_jsonb(source)::text image FROM (",
            quality_disposal_count_rows_sql!(),
            ") source WHERE id=? AND company_id=?"
        )
    };
}
pub const RD_ATTACHMENT_QUALITY_IMAGE: &str = "inventory_rd_attachment_quality_image";
const SQL_RD_ATTACHMENT_QUALITY_IMAGE: &str = attachment_quality_image_sql!();
const READ_ATTACHMENT_QUALITY_IMAGE: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_QUALITY_IMAGE,
    sql: SQL_RD_ATTACHMENT_QUALITY_IMAGE,
    bind_count: 2,
    scope: "holding",
};

pub const RD_ATTACHMENT_LOT_IMAGE: &str = "inventory_rd_attachment_lot_image";
const SQL_RD_ATTACHMENT_LOT_IMAGE: &str = r#"SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id)::text image FROM inventory_lots lot WHERE lot.company_id=? AND lot.id IN (SELECT jsonb_array_elements_text(?::jsonb))"#;
const READ_ATTACHMENT_LOT_IMAGE: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_LOT_IMAGE,
    sql: SQL_RD_ATTACHMENT_LOT_IMAGE,
    bind_count: 2,
    scope: "holding",
};

/// Shared manufacturing initial-physical count source image body. The
/// attachment witness and the branch-scoped source image append their own
/// fixed outer predicate so both plans stay byte-identical to the retired TS.
macro_rules! manufacturing_count_source_image_body_sql {
    () => {
        r#"SELECT c.id,c.company_id,c.journal_id,
 jsonb_build_object('count',to_jsonb(c),'lines',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM inventory_count_lines l WHERE l.count_id=c.id),
 'lots',(SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id) FROM inventory_count_lot_lines lot JOIN inventory_count_lines l ON l.id=lot.count_line_id WHERE l.count_id=c.id),
 'decisions',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM inventory_count_decisions d WHERE d.count_id=c.id),
 'moves',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM inventory_adjustment_moves m WHERE m.count_id=c.id),
 'receipt',to_jsonb(receipt),'mappingReceipt',to_jsonb(mapping),'proof',source.source_proof)::text image
 FROM inventory_counts c JOIN (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_manufacturingInitialPhysicalStockCount')) marker ON marker.id=c.id AND marker.company_id=c.company_id
 LEFT JOIN (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (SELECT r.* FROM command_receipts r WHERE
 (r.operation='commerce.manufacturing-posting-setup.initialize' AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='configured' AND r.result_json::jsonb->>'version'='1' AND r.authority_json::jsonb->>'companyId'=r.record_id)
 OR (r.operation='commerce.manufacturing-posting-setup.confirm-existing' AND jsonb_exists(r.result_json::jsonb,'_manufacturingExistingPostingSetup')
 AND r.authority_json::jsonb->>'companyId'=r.record_id AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='confirmed-existing' AND r.result_json::jsonb->>'version'='1'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'kind'='manufacturing-existing-posting-setup'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'companyId'=r.record_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'confirmationCommandId'=r.command_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'company_id'=r.record_id)) goods ON goods.command_id=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupCommandId' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupRequestHash'
 AND (goods.operation='commerce.manufacturing-posting-setup.initialize' OR goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'chart_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'chartId' AND goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'inventory_account_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'inventoryAccountId')
 WHERE NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'kind'='manufacturing-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source ON source.id=c.id AND source.company_id=c.company_id
 LEFT JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id
 LEFT JOIN command_receipts mapping ON mapping.command_id=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupCommandId'"#
    };
}
/// Native successor of the `attachment-read-sources` manufacturing source
/// image. The pinned literal is the exact rendered image read with the original
/// `id/company_id` binds on the caller's open unit.
pub const RD_ATTACHMENT_MANUFACTURING_COUNT_IMAGE: &str =
    "inventory_rd_attachment_manufacturing_count_image";
const SQL_RD_ATTACHMENT_MANUFACTURING_COUNT_IMAGE: &str = concat!(
    "SELECT image FROM (",
    manufacturing_count_source_image_body_sql!(),
    ") source WHERE id=? AND company_id=?"
);
const READ_ATTACHMENT_MANUFACTURING_COUNT_IMAGE: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_MANUFACTURING_COUNT_IMAGE,
    sql: SQL_RD_ATTACHMENT_MANUFACTURING_COUNT_IMAGE,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the retired `stockHistoryExistsSql` owner probe. The
/// caller executes the byte-identical six-source existence read on its unit.
pub const RD_STOCK_HISTORY_EXISTS: &str = "inventory_rd_stock_history_exists";
const SQL_RD_STOCK_HISTORY_EXISTS: &str = r#"SELECT EXISTS(SELECT 1 FROM commerce_stock s WHERE s.warehouse_id=? AND s.product_id=?) OR EXISTS(SELECT 1 FROM inventory_ledger m WHERE m.warehouse_id=? AND m.product_id=?) OR EXISTS(SELECT 1 FROM inventory_lot_balances b JOIN inventory_lots l ON l.id=b.lot_id WHERE b.warehouse_id=? AND l.product_id=?) OR EXISTS(SELECT 1 FROM inventory_order_reservations r WHERE r.warehouse_id=? AND r.product_id=?) OR EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "branch_id", "warehouse_id", "product_id", "reason", "due_date", "status", "created_by", "last_inspector", "last_result", "released_by", "release_reason", "released_at", "version", "created_at", "updated_at", "cancel_requested_by", "cancel_reason", "cancelled_by", "cancelled_at", "lot_id", "held_quantity_milli", "source_type", "source_id", "disposition_kind", "disposition_reason", "disposition_requested_by", "disposition_count_id", "disposed_by", "disposed_at", "spec_id", "spec_version", "quantity_scope", "disposition_quantity_milli" FROM inventory_quality_holds) inventory_quality_holds WHERE warehouse_id=? AND product_id=?) OR EXISTS(SELECT 1 FROM inventory_count_lines l JOIN inventory_counts c ON c.id=l.count_id WHERE c.warehouse_id=? AND l.product_id=? AND (?::text IS NULL OR c.id<>?) AND (c.status<>'cancelled' OR c.posted_at IS NOT NULL OR c.journal_id IS NOT NULL)) history"#;
const READ_STOCK_HISTORY_EXISTS: NativeStatement = NativeStatement {
    kind: RD_STOCK_HISTORY_EXISTS,
    sql: SQL_RD_STOCK_HISTORY_EXISTS,
    bind_count: 14,
    scope: "holding",
};

/// Native successor of the `recordIdExistsSql("inventory_counts")` point probe.
pub const RD_COUNT_RECORD_EXISTS: &str = "inventory_rd_count_record_exists";
const SQL_RD_COUNT_RECORD_EXISTS: &str = "SELECT 1 FROM inventory_counts WHERE id=?";
const READ_COUNT_RECORD_EXISTS: NativeStatement = NativeStatement {
    kind: RD_COUNT_RECORD_EXISTS,
    sql: SQL_RD_COUNT_RECORD_EXISTS,
    bind_count: 1,
    scope: "holding",
};

pub const RD_COUNT_MARKED_EXISTS: &str = "inventory_rd_count_marked_exists";
const SQL_RD_COUNT_MARKED_EXISTS: &str = r#"SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,?)) marker WHERE id=?"#;
const READ_COUNT_MARKED_EXISTS: NativeStatement = NativeStatement {
    kind: RD_COUNT_MARKED_EXISTS,
    sql: SQL_RD_COUNT_MARKED_EXISTS,
    bind_count: 2,
    scope: "holding",
};

pub const RD_INITIAL_COUNT_SOURCE_PROOF: &str = "inventory_rd_initial_count_source_proof";
const SQL_RD_INITIAL_COUNT_SOURCE_PROOF: &str = r#"SELECT source_proof::text proof FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_initialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupCommandId' AND goods.operation='commerce.sales-goods-posting-setup.initialize' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupRequestHash'
 WHERE jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'kind'='initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)"#;
const READ_INITIAL_COUNT_SOURCE_PROOF: NativeStatement = NativeStatement {
    kind: RD_INITIAL_COUNT_SOURCE_PROOF,
    sql: SQL_RD_INITIAL_COUNT_SOURCE_PROOF,
    bind_count: 4,
    scope: "holding",
};

pub const RD_POS_COUNT_SOURCE_PROOF: &str = "inventory_rd_pos_count_source_proof";
const SQL_RD_POS_COUNT_SOURCE_PROOF: &str = r#"SELECT source_proof::text proof FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_posInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupCommandId' AND goods.record_id=c.company_id AND goods.operation='commerce.pos-posting-setup.initialize' AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupRequestHash'
 JOIN pos_receipts bootstrap ON bootstrap.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapReceiptId' AND bootstrap.company_id=c.company_id AND bootstrap.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapRequestHash'
 JOIN pos_audit bootstrap_audit ON bootstrap_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapAuditId' AND bootstrap_audit.company_id=c.company_id AND bootstrap_audit.record_id=c.company_id AND bootstrap_audit.operation='settings.bootstrap' AND bootstrap_audit.branch_id IS NULL AND bootstrap_audit.details_json::jsonb->'result'=bootstrap.result_json::jsonb AND bootstrap.result_json::jsonb->>'id'=c.company_id AND bootstrap.result_json::jsonb->>'warehouseId'=c.warehouse_id
 JOIN pos_receipts approval ON approval.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalReceiptId' AND approval.company_id=c.company_id AND approval.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalRequestHash'
 JOIN pos_audit approval_audit ON approval_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalAuditId' AND approval_audit.company_id=c.company_id AND approval_audit.record_id=c.company_id AND approval_audit.operation='accounting.approve' AND approval_audit.branch_id IS NULL AND approval_audit.actor_id<>bootstrap_audit.actor_id AND approval_audit.details_json::jsonb->'result'=approval.result_json::jsonb AND approval.result_json::jsonb->>'id'=c.company_id AND approval.result_json::jsonb->>'state'='approved'
 WHERE to_regclass('inventory_pos_initial_physical_sources') IS NOT NULL AND jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount')
 AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'kind'='pos-initial-physical-stock-count' AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'companyId'=c.company_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1' AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)"#;
const READ_POS_COUNT_SOURCE_PROOF: NativeStatement = NativeStatement {
    kind: RD_POS_COUNT_SOURCE_PROOF,
    sql: SQL_RD_POS_COUNT_SOURCE_PROOF,
    bind_count: 4,
    scope: "holding",
};

pub const RD_MANUFACTURING_COUNT_SOURCE_IMAGE: &str =
    "inventory_rd_manufacturing_count_source_image";
const SQL_RD_MANUFACTURING_COUNT_SOURCE_IMAGE: &str = concat!(
    "SELECT image FROM (",
    manufacturing_count_source_image_body_sql!(),
    ") source WHERE id=? AND company_id=? AND EXISTS(SELECT 1 FROM inventory_counts c WHERE c.id=source.id AND (?::text IS NULL OR c.branch_id=?))"
);
const READ_MANUFACTURING_COUNT_SOURCE_IMAGE: NativeStatement = NativeStatement {
    kind: RD_MANUFACTURING_COUNT_SOURCE_IMAGE,
    sql: SQL_RD_MANUFACTURING_COUNT_SOURCE_IMAGE,
    bind_count: 4,
    scope: "holding",
};

pub const RD_MANUFACTURING_COUNT_SOURCE_PROOF: &str =
    "inventory_rd_manufacturing_count_source_proof";
const SQL_RD_MANUFACTURING_COUNT_SOURCE_PROOF: &str = r#"SELECT source_proof::text proof FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (SELECT r.* FROM command_receipts r WHERE
 (r.operation='commerce.manufacturing-posting-setup.initialize' AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='configured' AND r.result_json::jsonb->>'version'='1' AND r.authority_json::jsonb->>'companyId'=r.record_id)
 OR (r.operation='commerce.manufacturing-posting-setup.confirm-existing' AND jsonb_exists(r.result_json::jsonb,'_manufacturingExistingPostingSetup')
 AND r.authority_json::jsonb->>'companyId'=r.record_id AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='confirmed-existing' AND r.result_json::jsonb->>'version'='1'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'kind'='manufacturing-existing-posting-setup'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'companyId'=r.record_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'confirmationCommandId'=r.command_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'company_id'=r.record_id)) goods ON goods.command_id=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupCommandId' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupRequestHash'
 AND (goods.operation='commerce.manufacturing-posting-setup.initialize' OR goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'chart_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'chartId' AND goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'inventory_account_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'inventoryAccountId')
 WHERE NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'kind'='manufacturing-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)"#;
const READ_MANUFACTURING_COUNT_SOURCE_PROOF: NativeStatement = NativeStatement {
    kind: RD_MANUFACTURING_COUNT_SOURCE_PROOF,
    sql: SQL_RD_MANUFACTURING_COUNT_SOURCE_PROOF,
    bind_count: 4,
    scope: "holding",
};

pub const RD_SERVICE_COUNT_SOURCE_PROOF: &str = "inventory_rd_service_count_source_proof";
const SQL_RD_SERVICE_COUNT_SOURCE_PROOF: &str = concat!(
    r#"SELECT source_proof::text proof FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (SELECT receipt.command_id,receipt.record_id company_id,receipt.request_hash,receipt.result_json::jsonb->'_servicePartsPostingSetup' source_proof,receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping' mapping
 FROM command_receipts receipt WHERE to_regclass('commerce_service_parts_posting_sources') IS NOT NULL
 AND receipt.operation IN ('commerce.service-parts-posting-setup.initialize','commerce.service-parts-posting-setup.confirm-existing')
 AND receipt.authority_json::jsonb->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->>'id'=receipt.record_id AND receipt.result_json::jsonb->>'version'='1'
 AND receipt.result_json::jsonb->>'status'=CASE receipt.operation WHEN 'commerce.service-parts-posting-setup.initialize' THEN 'configured' ELSE 'confirmed-existing' END
 AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'kind'='service-parts-posting-setup' AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'commandId'=receipt.command_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping'->>'company_id'=receipt.record_id) goods ON goods.command_id=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'serviceSetupCommandId' AND goods.company_id=c.company_id AND goods.request_hash=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'serviceSetupRequestHash'
 AND goods.mapping->>'chart_id'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'chartId' AND goods.mapping->>'inventory_account_id'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'inventoryAccountId' AND goods.mapping->>'currency'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'currency'"#,
    " \n",
    r#" WHERE to_regclass('inventory_service_initial_physical_sources') IS NOT NULL AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'_serviceInitialPhysicalStockCount') AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'kind'='service-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)"#
);
const READ_SERVICE_COUNT_SOURCE_PROOF: NativeStatement = NativeStatement {
    kind: RD_SERVICE_COUNT_SOURCE_PROOF,
    sql: SQL_RD_SERVICE_COUNT_SOURCE_PROOF,
    bind_count: 4,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_service_count_source_image`. The Rust
/// registry owns the exact statement (the retired TS
/// `serviceInitialPhysicalStockSourceImages` body under the same
/// branch-scoped outer predicate as the manufacturing/POS source images);
/// the caller supplies `[id, company_id, branch_id, branch_id]` on its unit.
pub const RD_SERVICE_COUNT_SOURCE_IMAGE: &str = "inventory_rd_service_count_source_image";
const SQL_RD_SERVICE_COUNT_SOURCE_IMAGE: &str = concat!(
    r#"SELECT image FROM (SELECT c.id,c.company_id,c.journal_id,
 jsonb_build_object('count',to_jsonb(c),'lines',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM inventory_count_lines l WHERE l.count_id=c.id),
 'lots',(SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id) FROM inventory_count_lot_lines lot JOIN inventory_count_lines l ON l.id=lot.count_line_id WHERE l.count_id=c.id),
 'decisions',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM inventory_count_decisions d WHERE d.count_id=c.id),
 'moves',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM inventory_adjustment_moves m WHERE m.count_id=c.id),
 'receipt',to_jsonb(receipt),'mappingReceipt',to_jsonb(mapping),'proof',source.source_proof)::text image
 FROM inventory_counts c JOIN (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_serviceInitialPhysicalStockCount')) marker ON marker.id=c.id
 LEFT JOIN (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (SELECT receipt.command_id,receipt.record_id company_id,receipt.request_hash,receipt.result_json::jsonb->'_servicePartsPostingSetup' source_proof,receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping' mapping
 FROM command_receipts receipt WHERE to_regclass('commerce_service_parts_posting_sources') IS NOT NULL
 AND receipt.operation IN ('commerce.service-parts-posting-setup.initialize','commerce.service-parts-posting-setup.confirm-existing')
 AND receipt.authority_json::jsonb->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->>'id'=receipt.record_id AND receipt.result_json::jsonb->>'version'='1'
 AND receipt.result_json::jsonb->>'status'=CASE receipt.operation WHEN 'commerce.service-parts-posting-setup.initialize' THEN 'configured' ELSE 'confirmed-existing' END
 AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'kind'='service-parts-posting-setup' AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'commandId'=receipt.command_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping'->>'company_id'=receipt.record_id) goods ON goods.command_id=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'serviceSetupCommandId' AND goods.company_id=c.company_id AND goods.request_hash=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'serviceSetupRequestHash'
 AND goods.mapping->>'chart_id'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'chartId' AND goods.mapping->>'inventory_account_id'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'inventoryAccountId' AND goods.mapping->>'currency'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'currency'"#,
    " \n",
    r#" WHERE to_regclass('inventory_service_initial_physical_sources') IS NOT NULL AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'_serviceInitialPhysicalStockCount') AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'kind'='service-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source ON source.id=c.id AND source.company_id=c.company_id
 LEFT JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id
 LEFT JOIN command_receipts mapping ON mapping.command_id=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'serviceSetupCommandId') source WHERE id=? AND company_id=? AND EXISTS(SELECT 1 FROM inventory_counts c WHERE c.id=source.id AND (?::text IS NULL OR c.branch_id=?))"#
);
const READ_SERVICE_COUNT_SOURCE_IMAGE: NativeStatement = NativeStatement {
    kind: RD_SERVICE_COUNT_SOURCE_IMAGE,
    sql: SQL_RD_SERVICE_COUNT_SOURCE_IMAGE,
    bind_count: 4,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_pos_count_source_image`. The Rust registry owns the exact
/// statement; the caller supplies the original binds on its open unit.
pub const INVENTORY_RD_POS_COUNT_SOURCE_IMAGE: &str = "inventory_rd_pos_count_source_image";
const SQL_INVENTORY_RD_POS_COUNT_SOURCE_IMAGE: &str = r#"SELECT image FROM (SELECT c.id,c.company_id,c.journal_id,jsonb_build_object('count',to_jsonb(c),'lines',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM inventory_count_lines l WHERE l.count_id=c.id),'lots',(SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id) FROM inventory_count_lot_lines lot JOIN inventory_count_lines l ON l.id=lot.count_line_id WHERE l.count_id=c.id),'decisions',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM inventory_count_decisions d WHERE d.count_id=c.id),'moves',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM inventory_adjustment_moves m WHERE m.count_id=c.id),'receipt',to_jsonb(receipt),'mappingReceipt',to_jsonb(mapping),'bootstrapReceipt',to_jsonb(bootstrap),'bootstrapAudit',to_jsonb(bootstrap_audit),'approvalReceipt',to_jsonb(approval),'approvalAudit',to_jsonb(approval_audit),'proof',source.source_proof)::text image
 FROM inventory_counts c JOIN (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_posInitialPhysicalStockCount')) marker ON marker.id=c.id
 LEFT JOIN (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_posInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupCommandId' AND goods.record_id=c.company_id AND goods.operation='commerce.pos-posting-setup.initialize' AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupRequestHash'
 JOIN pos_receipts bootstrap ON bootstrap.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapReceiptId' AND bootstrap.company_id=c.company_id AND bootstrap.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapRequestHash'
 JOIN pos_audit bootstrap_audit ON bootstrap_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapAuditId' AND bootstrap_audit.company_id=c.company_id AND bootstrap_audit.record_id=c.company_id AND bootstrap_audit.operation='settings.bootstrap' AND bootstrap_audit.branch_id IS NULL AND bootstrap_audit.details_json::jsonb->'result'=bootstrap.result_json::jsonb AND bootstrap.result_json::jsonb->>'id'=c.company_id AND bootstrap.result_json::jsonb->>'warehouseId'=c.warehouse_id
 JOIN pos_receipts approval ON approval.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalReceiptId' AND approval.company_id=c.company_id AND approval.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalRequestHash'
 JOIN pos_audit approval_audit ON approval_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalAuditId' AND approval_audit.company_id=c.company_id AND approval_audit.record_id=c.company_id AND approval_audit.operation='accounting.approve' AND approval_audit.branch_id IS NULL AND approval_audit.actor_id<>bootstrap_audit.actor_id AND approval_audit.details_json::jsonb->'result'=approval.result_json::jsonb AND approval.result_json::jsonb->>'id'=c.company_id AND approval.result_json::jsonb->>'state'='approved'
 WHERE to_regclass('inventory_pos_initial_physical_sources') IS NOT NULL AND jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount')
 AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'kind'='pos-initial-physical-stock-count' AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'companyId'=c.company_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1' AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source ON source.id=c.id AND source.company_id=c.company_id
 LEFT JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id
 LEFT JOIN command_receipts mapping ON mapping.command_id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupCommandId'
 LEFT JOIN pos_receipts bootstrap ON bootstrap.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapReceiptId'
 LEFT JOIN pos_audit bootstrap_audit ON bootstrap_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapAuditId'
 LEFT JOIN pos_receipts approval ON approval.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalReceiptId'
 LEFT JOIN pos_audit approval_audit ON approval_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalAuditId') source WHERE id=? AND company_id=? AND EXISTS(SELECT 1 FROM inventory_counts c WHERE c.id=source.id AND (?::text IS NULL OR c.branch_id=?))"#;
const READ_INVENTORY_RD_POS_COUNT_SOURCE_IMAGE: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_POS_COUNT_SOURCE_IMAGE,
    sql: SQL_INVENTORY_RD_POS_COUNT_SOURCE_IMAGE,
    bind_count: 4,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_initial_entry_initial_history`. The Rust registry owns the exact
/// statement; the caller supplies the original binds on its open unit.
pub const INVENTORY_RD_INITIAL_ENTRY_INITIAL_HISTORY: &str =
    "inventory_rd_initial_entry_initial_history";
const SQL_INVENTORY_RD_INITIAL_ENTRY_INITIAL_HISTORY: &str = concat!(
    r#"WITH initial_entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) initial_entry_scope CROSS JOIN initial_entry_clock
 WHERE a.id=? AND a.user_id=? AND a.role=? AND a.company_id=initial_entry_scope.company_id AND a.version=?::bigint AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=initial_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=initial_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=initial_entry_scope.department_id))
"#,
    " ",
    r#"
 AND TRUE AND TRUE AND TRUE
 AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))"#,
);
const READ_INVENTORY_RD_INITIAL_ENTRY_INITIAL_HISTORY: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_INITIAL_ENTRY_INITIAL_HISTORY,
    sql: SQL_INVENTORY_RD_INITIAL_ENTRY_INITIAL_HISTORY,
    bind_count: 9,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_initial_entry_initial_new`. The Rust registry owns the exact
/// statement; the caller supplies the original binds on its open unit.
pub const INVENTORY_RD_INITIAL_ENTRY_INITIAL_NEW: &str = "inventory_rd_initial_entry_initial_new";
const SQL_INVENTORY_RD_INITIAL_ENTRY_INITIAL_NEW: &str = r#"WITH initial_entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) initial_entry_scope CROSS JOIN initial_entry_clock
 WHERE a.id=? AND a.user_id=? AND a.role=? AND a.company_id=initial_entry_scope.company_id AND a.version=?::bigint AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=initial_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=initial_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=initial_entry_scope.department_id))
 AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=initial_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=initial_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=initial_entry_scope.department_id))
 AND TRUE AND TRUE AND TRUE
 AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='sales' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms)))) AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='pos' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))) OR (EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))) OR (EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='sales' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))) OR (EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='manufacturing' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms)))) AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='sales' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))))"#;
const READ_INVENTORY_RD_INITIAL_ENTRY_INITIAL_NEW: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_INITIAL_ENTRY_INITIAL_NEW,
    sql: SQL_INVENTORY_RD_INITIAL_ENTRY_INITIAL_NEW,
    bind_count: 12,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_initial_entry_manufacturing_history`. The Rust registry owns the exact
/// statement; the caller supplies the original binds on its open unit.
pub const INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_HISTORY: &str =
    "inventory_rd_initial_entry_manufacturing_history";
const SQL_INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_HISTORY: &str = concat!(
    r#"WITH initial_entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) initial_entry_scope CROSS JOIN initial_entry_clock
 WHERE a.id=? AND a.user_id=? AND a.role=? AND a.company_id=initial_entry_scope.company_id AND a.version=?::bigint AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=initial_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=initial_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=initial_entry_scope.department_id))
"#,
    " ",
    r#"
 AND TRUE AND TRUE AND TRUE
 AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1)))"#,
);
const READ_INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_HISTORY: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_HISTORY,
    sql: SQL_INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_HISTORY,
    bind_count: 9,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_initial_entry_manufacturing_new`. The Rust registry owns the exact
/// statement; the caller supplies the original binds on its open unit.
pub const INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_NEW: &str =
    "inventory_rd_initial_entry_manufacturing_new";
const SQL_INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_NEW: &str = r#"WITH initial_entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) initial_entry_scope CROSS JOIN initial_entry_clock
 WHERE a.id=? AND a.user_id=? AND a.role=? AND a.company_id=initial_entry_scope.company_id AND a.version=?::bigint AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=initial_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=initial_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=initial_entry_scope.department_id))
 AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=initial_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=initial_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=initial_entry_scope.department_id))
 AND TRUE AND TRUE AND TRUE
 AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='manufacturing' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms)))) AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='manufacturing' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms)))) AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='pos' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))) OR (EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))) OR (EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='sales' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))) OR (EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='manufacturing' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms)))) AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='manufacturing' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))))"#;
const READ_INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_NEW: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_NEW,
    sql: SQL_INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_NEW,
    bind_count: 12,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_initial_entry_pos_history`. The Rust registry owns the exact
/// statement; the caller supplies the original binds on its open unit.
pub const INVENTORY_RD_INITIAL_ENTRY_POS_HISTORY: &str = "inventory_rd_initial_entry_pos_history";
const SQL_INVENTORY_RD_INITIAL_ENTRY_POS_HISTORY: &str = concat!(
    r#"WITH initial_entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) initial_entry_scope CROSS JOIN initial_entry_clock
 WHERE a.id=? AND a.user_id=? AND a.role=? AND a.company_id=initial_entry_scope.company_id AND a.version=?::bigint AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=initial_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=initial_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=initial_entry_scope.department_id))
"#,
    " ",
    r#"
 AND TRUE AND TRUE AND TRUE
 AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)))"#,
);
const READ_INVENTORY_RD_INITIAL_ENTRY_POS_HISTORY: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_INITIAL_ENTRY_POS_HISTORY,
    sql: SQL_INVENTORY_RD_INITIAL_ENTRY_POS_HISTORY,
    bind_count: 9,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_initial_entry_pos_new`. The Rust registry owns the exact
/// statement; the caller supplies the original binds on its open unit.
pub const INVENTORY_RD_INITIAL_ENTRY_POS_NEW: &str = "inventory_rd_initial_entry_pos_new";
const SQL_INVENTORY_RD_INITIAL_ENTRY_POS_NEW: &str = r#"WITH initial_entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) initial_entry_scope CROSS JOIN initial_entry_clock
 WHERE a.id=? AND a.user_id=? AND a.role=? AND a.company_id=initial_entry_scope.company_id AND a.version=?::bigint AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=initial_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=initial_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=initial_entry_scope.department_id))
 AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=initial_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=initial_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=initial_entry_scope.department_id))
 AND TRUE AND TRUE AND TRUE
 AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='pos' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms)))) AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='pos' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))) OR (EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))) OR (EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='sales' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))) OR (EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='manufacturing' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms)))) AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='pos' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))))"#;
const READ_INVENTORY_RD_INITIAL_ENTRY_POS_NEW: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_INITIAL_ENTRY_POS_NEW,
    sql: SQL_INVENTORY_RD_INITIAL_ENTRY_POS_NEW,
    bind_count: 12,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_initial_entry_service_history`. The Rust registry owns the exact
/// statement; the caller supplies the original binds on its open unit.
pub const INVENTORY_RD_INITIAL_ENTRY_SERVICE_HISTORY: &str =
    "inventory_rd_initial_entry_service_history";
const SQL_INVENTORY_RD_INITIAL_ENTRY_SERVICE_HISTORY: &str = concat!(
    r#"WITH initial_entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) initial_entry_scope CROSS JOIN initial_entry_clock
 WHERE a.id=? AND a.user_id=? AND a.role=? AND a.company_id=initial_entry_scope.company_id AND a.version=?::bigint AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=initial_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=initial_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=initial_entry_scope.department_id))
"#,
    " ",
    r#"
 AND TRUE AND TRUE AND TRUE
 AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service-parts-assets' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='service' AND parent.package_version IN (1)))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=initial_entry_scope.company_id AND starts_at<=initial_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=initial_entry_scope.company_id AND retained_at<=initial_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='service' AND purchase.package_version=1)))"#,
);
const READ_INVENTORY_RD_INITIAL_ENTRY_SERVICE_HISTORY: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_INITIAL_ENTRY_SERVICE_HISTORY,
    sql: SQL_INVENTORY_RD_INITIAL_ENTRY_SERVICE_HISTORY,
    bind_count: 9,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_initial_entry_service_new`. The Rust registry owns the exact
/// statement; the caller supplies the original binds on its open unit.
pub const INVENTORY_RD_INITIAL_ENTRY_SERVICE_NEW: &str = "inventory_rd_initial_entry_service_new";
const SQL_INVENTORY_RD_INITIAL_ENTRY_SERVICE_NEW: &str = r#"WITH initial_entry_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) initial_entry_scope CROSS JOIN initial_entry_clock
 WHERE a.id=? AND a.user_id=? AND a.role=? AND a.company_id=initial_entry_scope.company_id AND a.version=?::bigint AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=initial_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=initial_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=initial_entry_scope.department_id))
 AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=initial_entry_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=initial_entry_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=initial_entry_scope.department_id))
 AND TRUE AND TRUE AND TRUE
 AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='service' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms)))) AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='service-parts-assets' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms)) AND EXISTS(SELECT 1 FROM company_package_grants parent WHERE parent.company_id=initial_entry_scope.company_id AND parent.package_id='service' AND parent.package_version IN (1) AND parent.starts_at<=initial_entry_clock.now_ms AND parent.state='active' AND (parent.ends_at IS NULL OR parent.ends_at>initial_entry_clock.now_ms)))) AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=initial_entry_scope.company_id AND purchase.package_id='service' AND purchase.package_version=1 AND purchase.starts_at<=initial_entry_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>initial_entry_clock.now_ms))))"#;
const READ_INVENTORY_RD_INITIAL_ENTRY_SERVICE_NEW: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_INITIAL_ENTRY_SERVICE_NEW,
    sql: SQL_INVENTORY_RD_INITIAL_ENTRY_SERVICE_NEW,
    bind_count: 12,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_count_scope_allowed`. The Rust registry owns the exact
/// statement; the caller supplies the original binds on its open unit.
pub const INVENTORY_RD_COUNT_SCOPE_ALLOWED: &str = "inventory_rd_count_scope_allowed";
const SQL_INVENTORY_RD_COUNT_SCOPE_ALLOWED: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=count_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,?)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=count_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=count_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) count_scope"#;
const READ_INVENTORY_RD_COUNT_SCOPE_ALLOWED: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_SCOPE_ALLOWED,
    sql: SQL_INVENTORY_RD_COUNT_SCOPE_ALLOWED,
    bind_count: 6,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_landed_cost_scope_allowed`. The Rust registry owns the exact
/// statement; the caller supplies the original binds on its open unit.
pub const INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED: &str = "inventory_rd_landed_cost_scope_allowed";
const SQL_INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=landed_cost_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,?)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=landed_cost_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=landed_cost_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) landed_cost_scope"#;
const READ_INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED,
    sql: SQL_INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED,
    bind_count: 6,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_transfer_scope_allowed`. The Rust registry owns the exact
/// statement; the caller supplies the original binds on its open unit.
pub const INVENTORY_RD_TRANSFER_SCOPE_ALLOWED: &str = "inventory_rd_transfer_scope_allowed";
const SQL_INVENTORY_RD_TRANSFER_SCOPE_ALLOWED: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=transfer_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,?)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=transfer_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=transfer_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) transfer_scope"#;
const READ_INVENTORY_RD_TRANSFER_SCOPE_ALLOWED: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_TRANSFER_SCOPE_ALLOWED,
    sql: SQL_INVENTORY_RD_TRANSFER_SCOPE_ALLOWED,
    bind_count: 6,
    scope: "holding",
};

/// Byte-identical closed variants of the count-history visibility gate. The
/// predicate is stored once; each variant combines the same predicate with the
/// original current-assignment and package-enforcement outcome.
macro_rules! inventory_counts_predicate {
    () => {
        include_str!("native-inventory-counts-predicate.sql")
    };
}
macro_rules! inventory_counts_where {
    ($current:literal, enforced) => {
        concat!(
            include_str!("native-inventory-counts-where-prefix.sql"),
            $current,
            " AND ",
            inventory_counts_predicate!(),
            " ELSE ",
            inventory_counts_predicate!(),
            " END)"
        )
    };
    ($current:literal, plain) => {
        concat!(
            include_str!("native-inventory-counts-where-prefix.sql"),
            $current,
            " AND ",
            inventory_counts_predicate!(),
            " ELSE TRUE END)"
        )
    };
}
const SQL_INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT: &str = concat!(
    "SELECT 1 FROM inventory_counts c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND ",
    inventory_counts_where!("TRUE", enforced),
    " LIMIT 1"
);
const SQL_INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT: &str = concat!(
    include_str!("native-inventory-counts-head.sql"),
    inventory_counts_where!("TRUE", enforced),
    " ORDER BY c.updated_at DESC LIMIT 250"
);
const SQL_INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT: &str = concat!(
    "SELECT 1 FROM inventory_counts c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND ",
    inventory_counts_where!("TRUE", plain),
    " LIMIT 1"
);
const SQL_INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT: &str = concat!(
    include_str!("native-inventory-counts-head.sql"),
    inventory_counts_where!("TRUE", plain),
    " ORDER BY c.updated_at DESC LIMIT 250"
);
const SQL_INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE: &str = concat!(
    "SELECT 1 FROM inventory_counts c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND ",
    inventory_counts_where!("FALSE", enforced),
    " LIMIT 1"
);
const SQL_INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE: &str = concat!(
    include_str!("native-inventory-counts-head.sql"),
    inventory_counts_where!("FALSE", enforced),
    " ORDER BY c.updated_at DESC LIMIT 250"
);
const SQL_INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE: &str = concat!(
    "SELECT 1 FROM inventory_counts c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND ",
    inventory_counts_where!("FALSE", plain),
    " LIMIT 1"
);
const SQL_INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE: &str = concat!(
    include_str!("native-inventory-counts-head.sql"),
    inventory_counts_where!("FALSE", plain),
    " ORDER BY c.updated_at DESC LIMIT 250"
);
const SQL_INVENTORY_RD_COUNT_HISTORY_LIST_CONTEXTLESS: &str = concat!(
    include_str!("native-inventory-counts-head.sql"),
    "TRUE ORDER BY c.updated_at DESC LIMIT 250"
);
const SQL_INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT: &str = concat!(
    include_str!("native-inventory-counts-page-head.sql"),
    inventory_counts_where!("TRUE", enforced)
);
const SQL_INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT: &str = concat!(
    include_str!("native-inventory-counts-page-head.sql"),
    inventory_counts_where!("TRUE", plain)
);
const SQL_INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE: &str = concat!(
    include_str!("native-inventory-counts-page-head.sql"),
    inventory_counts_where!("FALSE", enforced)
);
const SQL_INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE: &str = concat!(
    include_str!("native-inventory-counts-page-head.sql"),
    inventory_counts_where!("FALSE", plain)
);
pub const INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT: &str =
    "inventory_rd_count_history_probe_enforced_current";
const READ_INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT,
    bind_count: 3,
    scope: "holding",
};

pub const INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT: &str =
    "inventory_rd_count_history_list_enforced_current";
const READ_INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT,
    bind_count: 3,
    scope: "holding",
};

pub const INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT: &str =
    "inventory_rd_count_history_probe_plain_current";
const READ_INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT,
    bind_count: 3,
    scope: "holding",
};

pub const INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT: &str =
    "inventory_rd_count_history_list_plain_current";
const READ_INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT,
    bind_count: 3,
    scope: "holding",
};

pub const INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE: &str =
    "inventory_rd_count_history_probe_enforced_stale";
const READ_INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE,
    bind_count: 3,
    scope: "holding",
};

pub const INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE: &str =
    "inventory_rd_count_history_list_enforced_stale";
const READ_INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE,
    bind_count: 3,
    scope: "holding",
};

pub const INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE: &str =
    "inventory_rd_count_history_probe_plain_stale";
const READ_INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE,
    bind_count: 3,
    scope: "holding",
};

pub const INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE: &str =
    "inventory_rd_count_history_list_plain_stale";
const READ_INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE,
    bind_count: 3,
    scope: "holding",
};

pub const INVENTORY_RD_COUNT_HISTORY_LIST_CONTEXTLESS: &str =
    "inventory_rd_count_history_list_contextless";
const READ_INVENTORY_RD_COUNT_HISTORY_LIST_CONTEXTLESS: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_LIST_CONTEXTLESS,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_LIST_CONTEXTLESS,
    bind_count: 3,
    scope: "holding",
};

/// Owner-native fixed read `inventory_rd_count_history_page_enforced_current`.
/// The Rust registry owns the exact paged count-list statement retired from
/// `inventory-counts.ts` (`readPage`); the caller supplies
/// `[company_id, branch_id, branch_id, status, status, query, query]`.
pub const INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT: &str =
    "inventory_rd_count_history_page_enforced_current";
const READ_INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT,
    bind_count: 7,
    scope: "holding",
};

pub const INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT: &str =
    "inventory_rd_count_history_page_plain_current";
const READ_INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT,
    bind_count: 7,
    scope: "holding",
};

pub const INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE: &str =
    "inventory_rd_count_history_page_enforced_stale";
const READ_INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE,
    bind_count: 7,
    scope: "holding",
};

pub const INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE: &str =
    "inventory_rd_count_history_page_plain_stale";
const READ_INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE,
    sql: SQL_INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE,
    bind_count: 7,
    scope: "holding",
};

pub const INVENTORY_RD_COUNT_INITIAL_DESTINATIONS: &str = "inventory_rd_count_initial_destinations";
const SQL_INVENTORY_RD_COUNT_INITIAL_DESTINATIONS: &str =
    include_str!("native-inventory-count-record-destinations.sql");
const READ_INVENTORY_RD_COUNT_INITIAL_DESTINATIONS: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_COUNT_INITIAL_DESTINATIONS,
    sql: SQL_INVENTORY_RD_COUNT_INITIAL_DESTINATIONS,
    bind_count: 4,
    scope: "holding",
};

pub const INVENTORY_RD_TRANSIT_SCOPED: &str = "inventory_rd_transit_scoped";
const SQL_INVENTORY_RD_TRANSIT_SCOPED: &str = include_str!("native-inventory-transit-scoped.sql");
const READ_INVENTORY_RD_TRANSIT_SCOPED: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_TRANSIT_SCOPED,
    sql: SQL_INVENTORY_RD_TRANSIT_SCOPED,
    bind_count: 5,
    scope: "holding",
};

pub const INVENTORY_RD_TRANSIT_LIST: &str = "inventory_rd_transit_list";
const SQL_INVENTORY_RD_TRANSIT_LIST: &str = include_str!("native-inventory-transit-list.sql");
const READ_INVENTORY_RD_TRANSIT_LIST: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_TRANSIT_LIST,
    sql: SQL_INVENTORY_RD_TRANSIT_LIST,
    bind_count: 4,
    scope: "holding",
};

pub const INVENTORY_RD_TRANSIT_LINES: &str = "inventory_rd_transit_lines";
const SQL_INVENTORY_RD_TRANSIT_LINES: &str = include_str!("native-inventory-transit-lines.sql");
const READ_INVENTORY_RD_TRANSIT_LINES: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_TRANSIT_LINES,
    sql: SQL_INVENTORY_RD_TRANSIT_LINES,
    bind_count: 1,
    scope: "holding",
};

pub const INVENTORY_RD_LANDED_ATTACHMENT_IMAGE: &str = "inventory_rd_landed_attachment_image";
const SQL_INVENTORY_RD_LANDED_ATTACHMENT_IMAGE: &str =
    include_str!("native-inventory-landed-attachment-image.sql");
const READ_INVENTORY_RD_LANDED_ATTACHMENT_IMAGE: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_LANDED_ATTACHMENT_IMAGE,
    sql: SQL_INVENTORY_RD_LANDED_ATTACHMENT_IMAGE,
    bind_count: 2,
    scope: "holding",
};

pub const INVENTORY_RD_LANDED_SOURCE: &str = "inventory_rd_landed_source";
const SQL_INVENTORY_RD_LANDED_SOURCE: &str = include_str!("native-inventory-landed-source.sql");
const READ_INVENTORY_RD_LANDED_SOURCE: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_LANDED_SOURCE,
    sql: SQL_INVENTORY_RD_LANDED_SOURCE,
    bind_count: 4,
    scope: "holding",
};

pub const INVENTORY_RD_QUALITY_COUNT_SOURCE: &str = "inventory_rd_quality_count_source";
const SQL_INVENTORY_RD_QUALITY_COUNT_SOURCE: &str =
    include_str!("native-inventory-quality-count-source.sql");
const READ_INVENTORY_RD_QUALITY_COUNT_SOURCE: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_QUALITY_COUNT_SOURCE,
    sql: SQL_INVENTORY_RD_QUALITY_COUNT_SOURCE,
    bind_count: 4,
    scope: "holding",
};

pub const INVENTORY_RD_QUALITY_PRODUCT_ENTRY: &str = "inventory_rd_quality_product_entry";
const SQL_INVENTORY_RD_QUALITY_PRODUCT_ENTRY: &str =
    include_str!("native-inventory-quality-product-entry.sql");
const READ_INVENTORY_RD_QUALITY_PRODUCT_ENTRY: NativeStatement = NativeStatement {
    kind: INVENTORY_RD_QUALITY_PRODUCT_ENTRY,
    sql: SQL_INVENTORY_RD_QUALITY_PRODUCT_ENTRY,
    bind_count: 9,
    scope: "holding",
};

pub const RD_COUNT_SCOPED: &str = "inventory_rd_count_scoped";
const SQL_RD_COUNT_SCOPED: &str = r#"SELECT c.*,w.name warehouse_name,chart.base_currency currency FROM inventory_counts c JOIN commerce_warehouses w ON w.id=c.warehouse_id JOIN commerce_settings s ON s.company_id=c.company_id JOIN finance_charts chart ON chart.id=s.chart_id AND chart.company_id=s.company_id WHERE c.id=? AND c.company_id=? AND (?::text IS NULL OR c.branch_id=?)"#;
const READ_COUNT_SCOPED: NativeStatement = NativeStatement {
    kind: RD_COUNT_SCOPED,
    sql: SQL_RD_COUNT_SCOPED,
    bind_count: 4,
    scope: "holding",
};

pub const RD_COUNT_LINES: &str = "inventory_rd_count_lines";
const SQL_RD_COUNT_LINES: &str = r#"SELECT l.*,p.sku,p.tracking_mode,s.quantity_milli current_quantity_milli,s.value_minor current_value_minor,COALESCE(s.version,0) current_version FROM inventory_count_lines l JOIN commerce_products p ON p.id=l.product_id LEFT JOIN (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s ON s.product_id=l.product_id AND s.warehouse_id=? WHERE l.count_id=? ORDER BY l.ordinal"#;
const READ_COUNT_LINES: NativeStatement = NativeStatement {
    kind: RD_COUNT_LINES,
    sql: SQL_RD_COUNT_LINES,
    bind_count: 2,
    scope: "holding",
};

pub const RD_COUNT_DECISIONS: &str = "inventory_rd_count_decisions";
const SQL_RD_COUNT_DECISIONS: &str = r#"SELECT d.*,COALESCE(p.legal_name,d.actor_id) actor_name FROM inventory_count_decisions d LEFT JOIN hr_people p ON p.user_id=d.actor_id AND p.company_id=? AND p.merged_into_id IS NULL WHERE d.count_id=? ORDER BY d.created_at DESC"#;
const READ_COUNT_DECISIONS: NativeStatement = NativeStatement {
    kind: RD_COUNT_DECISIONS,
    sql: SQL_RD_COUNT_DECISIONS,
    bind_count: 2,
    scope: "holding",
};

pub const RD_COMMERCE_STOCK_RESERVATIONS: &str = "inventory_rd_commerce_stock_reservations";
const SQL_RD_COMMERCE_STOCK_RESERVATIONS: &str = r#"SELECT s.*,COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0) reserved_milli,CASE WHEN EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "branch_id", "warehouse_id", "product_id", "reason", "due_date", "status", "created_by", "last_inspector", "last_result", "released_by", "release_reason", "released_at", "version", "created_at", "updated_at", "cancel_requested_by", "cancel_reason", "cancelled_by", "cancelled_at", "lot_id", "held_quantity_milli", "source_type", "source_id", "disposition_kind", "disposition_reason", "disposition_requested_by", "disposition_count_id", "disposed_by", "disposed_at", "spec_id", "spec_version", "quantity_scope", "disposition_quantity_milli" FROM inventory_quality_holds) h WHERE h.warehouse_id=s.warehouse_id AND h.product_id=s.product_id AND h.status NOT IN ('released','cancelled','disposed')) THEN 1 ELSE 0 END quality_held,p.sku,p.name,w.name warehouse_name FROM commerce_stock s JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=s.product_id JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) ORDER BY p.sku,w.name"#;
const READ_COMMERCE_STOCK_RESERVATIONS: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_STOCK_RESERVATIONS,
    sql: SQL_RD_COMMERCE_STOCK_RESERVATIONS,
    bind_count: 3,
    scope: "holding",
};

pub const RD_COMMERCE_LEDGER_HEAD: &str = "inventory_rd_commerce_ledger_head";
const SQL_RD_COMMERCE_LEDGER_HEAD: &str = r#"SELECT m.*,p.sku,w.name warehouse_name,m.source_number order_number,m.source_id order_id,m.movement_date fulfillment_date FROM inventory_ledger m JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=m.product_id JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=m.warehouse_id WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) ORDER BY m.created_at DESC LIMIT 100"#;
const READ_COMMERCE_LEDGER_HEAD: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_LEDGER_HEAD,
    sql: SQL_RD_COMMERCE_LEDGER_HEAD,
    bind_count: 3,
    scope: "holding",
};

pub const RD_COMMERCE_ORDER_LINE_STOCK: &str = "inventory_rd_commerce_order_line_stock";
const SQL_RD_COMMERCE_ORDER_LINE_STOCK: &str = r#"SELECT l.*,p.sku,p.unit,p.tracking_mode,COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE r.order_line_id=l.id),0) reserved_milli FROM (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps","item_type" FROM commerce_order_lines) l JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=l.product_id WHERE l.order_id=? ORDER BY l.ordinal"#;
const READ_COMMERCE_ORDER_LINE_STOCK: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_ORDER_LINE_STOCK,
    sql: SQL_RD_COMMERCE_ORDER_LINE_STOCK,
    bind_count: 1,
    scope: "holding",
};

pub const RD_COMMERCE_ORDER_RESERVATIONS: &str = "inventory_rd_commerce_order_reservations";
const SQL_RD_COMMERCE_ORDER_RESERVATIONS: &str = r#"SELECT r.*,l.description FROM inventory_order_reservations r JOIN (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps","item_type" FROM commerce_order_lines) l ON l.id=r.order_line_id WHERE l.order_id=? ORDER BY r.created_at DESC,r.id"#;
const READ_COMMERCE_ORDER_RESERVATIONS: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_ORDER_RESERVATIONS,
    sql: SQL_RD_COMMERCE_ORDER_RESERVATIONS,
    bind_count: 1,
    scope: "holding",
};

pub const RD_COMMERCE_LOT_AVAILABILITY: &str = "inventory_rd_commerce_lot_availability";
const SQL_RD_COMMERCE_LOT_AVAILABILITY: &str = r#"SELECT l.*,b.warehouse_id,b.quantity_milli,b.value_minor,b.version balance_version,CASE WHEN EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "branch_id", "warehouse_id", "product_id", "reason", "due_date", "status", "created_by", "last_inspector", "last_result", "released_by", "release_reason", "released_at", "version", "created_at", "updated_at", "cancel_requested_by", "cancel_reason", "cancelled_by", "cancelled_at", "lot_id", "held_quantity_milli", "source_type", "source_id", "disposition_kind", "disposition_reason", "disposition_requested_by", "disposition_count_id", "disposed_by", "disposed_at", "spec_id", "spec_version", "quantity_scope", "disposition_quantity_milli" FROM inventory_quality_holds) h WHERE h.lot_id=l.id AND h.warehouse_id=b.warehouse_id AND h.status NOT IN ('released','cancelled','disposed')) THEN 1 ELSE 0 END quality_held FROM inventory_lots l JOIN inventory_lot_balances b ON b.lot_id=l.id JOIN (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps","item_type" FROM commerce_order_lines) ol ON ol.product_id=l.product_id WHERE ol.order_id=? AND b.warehouse_id=? AND b.quantity_milli>0 ORDER BY l.expiry_date NULLS LAST,l.created_at,l.id"#;
const READ_COMMERCE_LOT_AVAILABILITY: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_LOT_AVAILABILITY,
    sql: SQL_RD_COMMERCE_LOT_AVAILABILITY,
    bind_count: 2,
    scope: "holding",
};

pub const RD_COMMERCE_QUALITY_HOLD_LINES: &str = "inventory_rd_commerce_quality_hold_lines";
const SQL_RD_COMMERCE_QUALITY_HOLD_LINES: &str = r#"SELECT h.*,rl.return_id,rl.id return_line_id,rl.condition_code,rl.condition_note,rl.quality_due_date,l.lot_code,l.serial_number FROM (SELECT "id", "company_id", "branch_id", "warehouse_id", "product_id", "reason", "due_date", "status", "created_by", "last_inspector", "last_result", "released_by", "release_reason", "released_at", "version", "created_at", "updated_at", "cancel_requested_by", "cancel_reason", "cancelled_by", "cancelled_at", "lot_id", "held_quantity_milli", "source_type", "source_id", "disposition_kind", "disposition_reason", "disposition_requested_by", "disposition_count_id", "disposed_by", "disposed_at", "spec_id", "spec_version", "quantity_scope", "disposition_quantity_milli" FROM inventory_quality_holds) h LEFT JOIN (SELECT "id","return_line_id","fulfillment_allocation_id","lot_id","quantity_milli","value_minor","snapshot_quantity_milli","snapshot_value_minor","snapshot_version" FROM commerce_return_lot_allocations) a ON h.source_type='customer_return' AND h.source_id=a.id JOIN (SELECT "id","return_id","fulfillment_line_id","product_id","quantity_milli","value_minor","subtotal_minor","tax_minor","ordinal","condition_code","condition_note","quality_due_date","expected_subtotal_minor" FROM commerce_return_lines) rl ON rl.id=COALESCE(a.return_line_id,h.source_id) OR (h.source_type='customer_return' AND h.source_id LIKE rl.id||':remainder:%') JOIN (SELECT "id","company_id","branch_id","order_id","fulfillment_id","invoice_id","kind","number","return_date","reason","status","subtotal_minor","tax_minor","total_minor","stock_journal_id","credit_journal_id","version","requested_by","approved_by","created_at","updated_at","credited_minor","refund_minor","base_credit_minor","base_credited_minor","base_refund_minor","fx_journal_id","goods_fx_journal_id" FROM commerce_returns) r ON r.id=rl.return_id LEFT JOIN inventory_lots l ON l.id=h.lot_id WHERE h.source_type='customer_return' AND r.order_id=? ORDER BY h.created_at,h.id"#;
const READ_COMMERCE_QUALITY_HOLD_LINES: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_QUALITY_HOLD_LINES,
    sql: SQL_RD_COMMERCE_QUALITY_HOLD_LINES,
    bind_count: 1,
    scope: "holding",
};

/// Native successors of the `inventory-transfers` options and detail reads.
/// Each plan is the exact statement the retired TypeScript literals bound on
/// the Inventory owner's tables and the closed Commerce/People projections;
/// the caller executes it on its already-open unit with the same binds and the
/// same `.all()` result shape. Authorization stays in the preceding gates.
pub const RD_TRANSFER_OPTION_LOTS: &str = "inventory_rd_transfer_option_lots";
const READ_TRANSFER_OPTION_LOTS: NativeStatement = NativeStatement {
    kind: RD_TRANSFER_OPTION_LOTS,
    sql: r#"SELECT l.*,b.warehouse_id,b.quantity_milli,b.value_minor,b.version balance_version,p.unit,CASE WHEN EXISTS(SELECT 1 FROM (SELECT warehouse_id, product_id, lot_id, status FROM inventory_quality_holds) h WHERE h.lot_id=l.id AND h.warehouse_id=b.warehouse_id AND h.status NOT IN ('released','cancelled','disposed')) THEN 1 ELSE 0 END quality_held FROM inventory_lots l JOIN inventory_lot_balances b ON b.lot_id=l.id JOIN commerce_products p ON p.id=l.product_id JOIN commerce_warehouses w ON w.id=b.warehouse_id WHERE l.company_id=? AND b.quantity_milli>0 AND (?::text IS NULL OR w.branch_id=?) ORDER BY l.expiry_date NULLS LAST,l.created_at,l.id"#,
    bind_count: 3,
    scope: "holding",
};

pub const RD_TRANSFER_DETAIL_LINES: &str = "inventory_rd_transfer_detail_lines";
const READ_TRANSFER_DETAIL_LINES: NativeStatement = NativeStatement {
    kind: RD_TRANSFER_DETAIL_LINES,
    sql: r#"SELECT l.*,p.sku,p.tracking_mode,COALESCE(s.version,0) current_version FROM inventory_transfer_lines l JOIN commerce_products p ON p.id=l.product_id LEFT JOIN (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s ON s.product_id=l.product_id AND s.warehouse_id=? WHERE l.transfer_id=? ORDER BY l.ordinal"#,
    bind_count: 2,
    scope: "holding",
};

pub const RD_TRANSFER_DETAIL_ALLOCATIONS: &str = "inventory_rd_transfer_detail_allocations";
const READ_TRANSFER_DETAIL_ALLOCATIONS: NativeStatement = NativeStatement {
    kind: RD_TRANSFER_DETAIL_ALLOCATIONS,
    sql: r#"SELECT a.*,l.lot_code,l.serial_number,l.expiry_date,b.quantity_milli current_quantity_milli,b.version current_balance_version FROM inventory_transfer_lot_allocations a JOIN inventory_lots l ON l.id=a.lot_id JOIN inventory_transfer_lines tl ON tl.id=a.transfer_line_id LEFT JOIN inventory_lot_balances b ON b.lot_id=a.lot_id AND b.warehouse_id=? WHERE tl.transfer_id=? ORDER BY tl.ordinal,l.expiry_date NULLS LAST,l.id"#,
    bind_count: 2,
    scope: "holding",
};

pub const RD_TRANSFER_DETAIL_DECISIONS: &str = "inventory_rd_transfer_detail_decisions";
const READ_TRANSFER_DETAIL_DECISIONS: NativeStatement = NativeStatement {
    kind: RD_TRANSFER_DETAIL_DECISIONS,
    sql: r#"SELECT d.*,COALESCE(p.legal_name,d.actor_id) actor_name FROM inventory_transfer_decisions d LEFT JOIN hr_people p ON p.user_id=d.actor_id AND p.company_id=? AND p.merged_into_id IS NULL WHERE d.transfer_id=? ORDER BY d.created_at DESC"#,
    bind_count: 2,
    scope: "holding",
};

/// Native successors of the `executive-main-evidence-sources` point reads.
/// The condition-built search variants stay in TypeScript; each point read is
/// the exact fixed statement the retired literal bound, executed on the
/// caller's unit with the same company/branch/id binds and `.first()` shape.
pub const RD_EXECUTIVE_AVAILABLE_STOCK_POINT: &str = "inventory_rd_executive_available_stock_point";
const READ_EXECUTIVE_AVAILABLE_STOCK_POINT: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_AVAILABLE_STOCK_POINT,
    sql: r#"SELECT * FROM (WITH reservations AS (
    SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli
    FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  )
  SELECT w.id warehouse_id,p.id product_id,p.sku,p.name product_name,p.unit,w.name warehouse_name,
    s.quantity_milli::text on_hand_milli,COALESCE(r.quantity_milli,0)::text reserved_milli,
    inventory_quarantined_quantity(w.id,p.id)::text quarantined_milli,
    GREATEST(s.quantity_milli::numeric-GREATEST(COALESCE(r.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0)::text available_milli,
    s.version stock_version
  FROM commerce_stock s JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id AND w.company_id=? AND w.status='active'
  JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=s.product_id AND p.company_id=w.company_id AND p.status='active'
  LEFT JOIN reservations r ON r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id
  WHERE (?::text IS NULL OR w.branch_id=?)) stock WHERE available_milli::numeric>0 AND warehouse_id=? AND product_id=?"#,
    bind_count: 5,
    scope: "holding",
};

pub const RD_EXECUTIVE_INVENTORY_SHORTAGE_POINT: &str =
    "inventory_rd_executive_inventory_shortage_point";
const READ_EXECUTIVE_INVENTORY_SHORTAGE_POINT: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_INVENTORY_SHORTAGE_POINT,
    sql: r#"SELECT * FROM (WITH reservations AS (
  SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli
  FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  )
  SELECT w.id warehouse_id,p.id product_id,p.sku,p.name product_name,p.unit,w.name warehouse_name,
    COALESCE(s.quantity_milli,0)::text on_hand_milli,COALESCE(r.quantity_milli,0)::text reserved_milli,
    inventory_quarantined_quantity(w.id,p.id)::text quarantined_milli,
    GREATEST(COALESCE(s.quantity_milli,0)::numeric-GREATEST(COALESCE(r.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0)::text available_milli,
    policy.current_reorder_point_milli::text approved_reorder_point_milli,policy.version policy_version,COALESCE(s.version,0) stock_version
  FROM inventory_reorder_policies policy
  JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=policy.warehouse_id AND w.company_id=policy.company_id AND w.status='active'
  JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=policy.product_id AND p.company_id=policy.company_id AND p.status='active'
  LEFT JOIN commerce_stock s ON s.warehouse_id=w.id AND s.product_id=p.id
  LEFT JOIN reservations r ON r.warehouse_id=w.id AND r.product_id=p.id
  WHERE policy.company_id=? AND policy.current_reorder_point_milli IS NOT NULL AND policy.retired_at IS NULL
    AND (?::text IS NULL OR w.branch_id=?)) shortages
    WHERE available_milli::numeric<approved_reorder_point_milli::numeric AND warehouse_id=? AND product_id=?"#,
    bind_count: 5,
    scope: "holding",
};

pub const RD_EXECUTIVE_STOCKED_LOCATION_POINT: &str =
    "inventory_rd_executive_stocked_location_point";
const READ_EXECUTIVE_STOCKED_LOCATION_POINT: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_STOCKED_LOCATION_POINT,
    sql: r#"SELECT * FROM (WITH reservations AS (
    SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli
    FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  )
  SELECT w.id warehouse_id,p.id product_id,p.sku,p.name product_name,p.unit,w.name warehouse_name,
    s.quantity_milli::text on_hand_milli,COALESCE(r.quantity_milli,0)::text reserved_milli,
    inventory_quarantined_quantity(w.id,p.id)::text quarantined_milli,
    GREATEST(s.quantity_milli::numeric-GREATEST(COALESCE(r.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0)::text available_milli,
    s.version stock_version
  FROM commerce_stock s JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id AND w.company_id=?
  JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=s.product_id AND p.company_id=w.company_id
  LEFT JOIN reservations r ON r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id
  WHERE s.quantity_milli>0) stock WHERE on_hand_milli::numeric>0 AND warehouse_id=? AND product_id=?"#,
    bind_count: 3,
    scope: "holding",
};

pub const RD_EXECUTIVE_INVENTORY_MOVEMENT_POINT: &str =
    "inventory_rd_executive_inventory_movement_point";
pub const RD_EXECUTIVE_AVAILABLE_STOCK_SEARCH: &str =
    "inventory_rd_executive_available_stock_search";
pub const RD_EXECUTIVE_INVENTORY_SHORTAGE_SEARCH: &str =
    "inventory_rd_executive_inventory_shortage_search";
pub const RD_EXECUTIVE_STOCKED_LOCATION_SEARCH: &str =
    "inventory_rd_executive_stocked_location_search";
pub const RD_EXECUTIVE_INVENTORY_MOVEMENT_SEARCH: &str =
    "inventory_rd_executive_inventory_movement_search";
const READ_EXECUTIVE_INVENTORY_MOVEMENT_POINT: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_INVENTORY_MOVEMENT_POINT,
    sql: r#"SELECT l.id,l.source_type,l.source_id,l.source_number,l.movement_date,l.quantity_milli::text quantity_milli,p.unit,p.sku,p.name product_name,w.id warehouse_id,w.name warehouse_name
    FROM inventory_ledger l JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=l.warehouse_id JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=l.product_id AND p.company_id=w.company_id
    WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND l.movement_date BETWEEN ? AND ? AND l.quantity_milli<>0 AND l.id=?"#,
    bind_count: 6,
    scope: "holding",
};

/// Native successors of the `commerce-joined-facts` return-lot allocation
/// reads. Each plan is the exact statement the retired TypeScript literals
/// bound with the closed Commerce projections inlined; the caller executes it
/// on its already-open unit with the same bind and `.all()` shape.
pub const RD_COMMERCE_RETURN_ALLOCATIONS_RETURNED: &str =
    "inventory_rd_commerce_return_allocations_returned";
const READ_COMMERCE_RETURN_ALLOCATIONS_RETURNED: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_RETURN_ALLOCATIONS_RETURNED,
    sql: r#"SELECT a.*,l.lot_code,l.serial_number,l.expiry_date,COALESCE((SELECT SUM(ra.quantity_milli) FROM (SELECT "id","return_line_id","fulfillment_allocation_id","lot_id","quantity_milli","value_minor","snapshot_quantity_milli","snapshot_value_minor","snapshot_version" FROM commerce_return_lot_allocations) ra JOIN (SELECT "id","return_id","fulfillment_line_id","product_id","quantity_milli","value_minor","subtotal_minor","tax_minor","ordinal","condition_code","condition_note","quality_due_date","expected_subtotal_minor" FROM commerce_return_lines) rl ON rl.id=ra.return_line_id JOIN (SELECT "id","company_id","branch_id","order_id","fulfillment_id","invoice_id","kind","number","return_date","reason","status","subtotal_minor","tax_minor","total_minor","stock_journal_id","credit_journal_id","version","requested_by","approved_by","created_at","updated_at","credited_minor","refund_minor","base_credit_minor","base_credited_minor","base_refund_minor","fx_journal_id","goods_fx_journal_id" FROM commerce_returns) r ON r.id=rl.return_id WHERE ra.fulfillment_allocation_id=a.id AND r.status!='rejected'),0) returned_milli FROM inventory_fulfillment_lot_allocations a JOIN inventory_lots l ON l.id=a.lot_id JOIN (SELECT "id","fulfillment_id","order_line_id","quantity_milli","value_minor","subtotal_minor","tax_minor","stock_currency" FROM commerce_fulfillment_lines) fl ON fl.id=a.fulfillment_line_id JOIN (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f ON f.id=fl.fulfillment_id WHERE f.order_id=? ORDER BY f.created_at,a.id"#,
    bind_count: 1,
    scope: "holding",
};

pub const RD_COMMERCE_RETURN_ALLOCATIONS_ORDER: &str =
    "inventory_rd_commerce_return_allocations_order";
const READ_COMMERCE_RETURN_ALLOCATIONS_ORDER: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_RETURN_ALLOCATIONS_ORDER,
    sql: r#"SELECT a.*,rl.return_id,l.lot_code,l.serial_number FROM (SELECT "id","return_line_id","fulfillment_allocation_id","lot_id","quantity_milli","value_minor","snapshot_quantity_milli","snapshot_value_minor","snapshot_version" FROM commerce_return_lot_allocations) a JOIN (SELECT "id","return_id","fulfillment_line_id","product_id","quantity_milli","value_minor","subtotal_minor","tax_minor","ordinal","condition_code","condition_note","quality_due_date","expected_subtotal_minor" FROM commerce_return_lines) rl ON rl.id=a.return_line_id JOIN inventory_lots l ON l.id=a.lot_id JOIN (SELECT "id","company_id","branch_id","order_id","fulfillment_id","invoice_id","kind","number","return_date","reason","status","subtotal_minor","tax_minor","total_minor","stock_journal_id","credit_journal_id","version","requested_by","approved_by","created_at","updated_at","credited_minor","refund_minor","base_credit_minor","base_credited_minor","base_refund_minor","fx_journal_id","goods_fx_journal_id" FROM commerce_returns) r ON r.id=rl.return_id WHERE r.order_id=? ORDER BY r.created_at,a.id"#,
    bind_count: 1,
    scope: "holding",
};

pub const RD_COMMERCE_RETURN_ALLOCATIONS_LINE: &str =
    "inventory_rd_commerce_return_allocations_line";
const READ_COMMERCE_RETURN_ALLOCATIONS_LINE: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_RETURN_ALLOCATIONS_LINE,
    sql: r#"SELECT a.*,l.tracking_mode FROM (SELECT "id","return_line_id","fulfillment_allocation_id","lot_id","quantity_milli","value_minor","snapshot_quantity_milli","snapshot_value_minor","snapshot_version" FROM commerce_return_lot_allocations) a JOIN inventory_lots l ON l.id=a.lot_id WHERE a.return_line_id=? ORDER BY a.id"#,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the `production-command-sources` available-material-lot
/// read. The plan is the exact statement the retired literal bound, with the
/// Manufacturing specification projection and the Quality hold exclusion
/// resolved; the caller executes it with the same three binds and `.all()`.
pub const RD_PRODUCTION_AVAILABLE_MATERIAL_LOTS: &str =
    "inventory_rd_production_available_material_lots";
const READ_PRODUCTION_AVAILABLE_MATERIAL_LOTS: NativeStatement = NativeStatement {
    kind: RD_PRODUCTION_AVAILABLE_MATERIAL_LOTS,
    sql: r#"SELECT l.*,b.quantity_milli,b.version balance_version FROM inventory_lots l JOIN inventory_lot_balances b ON b.lot_id=l.id
      JOIN manufacturing_specification_lines ml ON ml.product_id=l.product_id WHERE ml.specification_id=? AND l.company_id=? AND b.warehouse_id=? AND b.quantity_milli>0
      AND NOT EXISTS(SELECT 1 FROM (SELECT warehouse_id, product_id, lot_id, status FROM inventory_quality_holds) h WHERE h.warehouse_id=b.warehouse_id AND (h.lot_id=l.id OR (h.lot_id IS NULL AND h.product_id=l.product_id)) AND h.status NOT IN ('released','cancelled','disposed')) ORDER BY l.expiry_date NULLS LAST,l.id"#,
    bind_count: 3,
    scope: "holding",
};

/// Native successors of the `transfer-attachment-purchases` owner image. The
/// selected transfer/transit table is the only variance; both plans are the
/// exact statements the retired literal bound with two caller-unit binds.
pub const RD_TRANSFER_ATTACHMENT_IMAGE: &str = "inventory_rd_transfer_attachment_image";
const READ_TRANSFER_ATTACHMENT_IMAGE: NativeStatement = NativeStatement {
    kind: RD_TRANSFER_ATTACHMENT_IMAGE,
    sql: r#"SELECT (to_jsonb(transfer_file_source)-'version'-'updated_at')::text image FROM inventory_transfers transfer_file_source WHERE id=? AND company_id=?"#,
    bind_count: 2,
    scope: "holding",
};

pub const RD_TRANSIT_ATTACHMENT_IMAGE: &str = "inventory_rd_transit_attachment_image";
const READ_TRANSIT_ATTACHMENT_IMAGE: NativeStatement = NativeStatement {
    kind: RD_TRANSIT_ATTACHMENT_IMAGE,
    sql: r#"SELECT (to_jsonb(transfer_file_source)-'version'-'updated_at')::text image FROM inventory_transit transfer_file_source WHERE id=? AND company_id=?"#,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the fixed attachment-source image reads. Each target is
/// a distinct owner statement over Inventory's own document/child tables; the
/// caller selects the kind and executes it on its already-open unit.
pub const RD_ATTACHMENT_IMAGE_STOCK_COUNT: &str = "inventory_rd_attachment_image_stock_count";
const READ_ATTACHMENT_IMAGE_STOCK_COUNT: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_IMAGE_STOCK_COUNT,
    sql: r#"SELECT jsonb_build_object('count',to_jsonb(d),'lines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_count_lines child WHERE child.count_id=d.id),'lots',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_count_lot_lines child WHERE EXISTS(SELECT 1 FROM inventory_count_lines l WHERE l.id=child.count_line_id AND l.count_id=d.id)),'decisions',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_count_decisions child WHERE child.count_id=d.id),'moves',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_adjustment_moves child WHERE child.count_id=d.id))::text image,ARRAY[d.warehouse_id] warehouse_ids,ARRAY(SELECT product_id FROM inventory_count_lines WHERE count_id=d.id ORDER BY product_id) product_ids,ARRAY(SELECT source_lot_id FROM inventory_count_lot_lines cl JOIN inventory_count_lines l ON l.id=cl.count_line_id WHERE l.count_id=d.id AND cl.source_lot_id IS NOT NULL UNION SELECT result_lot_id FROM inventory_count_lot_lines cl JOIN inventory_count_lines l ON l.id=cl.count_line_id WHERE l.count_id=d.id) lot_ids,ARRAY[d.journal_id] journal_ids,NULL::text receipt_id,d.quality_hold_id FROM inventory_counts d WHERE d.id=? AND d.company_id=?"#,
    bind_count: 2,
    scope: "holding",
};
pub const RD_ATTACHMENT_IMAGE_LANDED_COST: &str = "inventory_rd_attachment_image_landed_cost";
const READ_ATTACHMENT_IMAGE_LANDED_COST: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_IMAGE_LANDED_COST,
    sql: r#"SELECT jsonb_build_object('cost',to_jsonb(d),'lines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_landed_cost_lines child WHERE child.landed_cost_id=d.id),'lots',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_landed_cost_lots child WHERE EXISTS(SELECT 1 FROM inventory_landed_cost_lines l WHERE l.id=child.landed_cost_line_id AND l.landed_cost_id=d.id)),'events',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_landed_cost_events child WHERE child.landed_cost_id=d.id),'moves',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_landed_cost_moves child WHERE child.landed_cost_id=d.id))::text image,ARRAY[]::text[] warehouse_ids,ARRAY(SELECT product_id FROM inventory_landed_cost_lines WHERE landed_cost_id=d.id ORDER BY product_id) product_ids,ARRAY(SELECT lot_id FROM inventory_landed_cost_lots cl JOIN inventory_landed_cost_lines l ON l.id=cl.landed_cost_line_id WHERE l.landed_cost_id=d.id) lot_ids,ARRAY[d.journal_id] journal_ids,d.fulfillment_id receipt_id FROM inventory_landed_costs d WHERE d.id=? AND d.company_id=?"#,
    bind_count: 2,
    scope: "holding",
};
pub const RD_ATTACHMENT_IMAGE_LOT: &str = "inventory_rd_attachment_image_lot";
const READ_ATTACHMENT_IMAGE_LOT: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_IMAGE_LOT,
    sql: r#"SELECT jsonb_build_object('lot',to_jsonb(d),'balances',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_lot_balances child WHERE child.lot_id=d.id),'moves',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_lot_moves child WHERE child.lot_id=d.id),'receiptAllocations',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_fulfillment_lot_allocations child WHERE child.lot_id=d.id),'transferAllocations',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_transfer_lot_allocations child WHERE child.lot_id=d.id),'transitLots',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_transit_lots child WHERE child.lot_id=d.id))::text image,ARRAY(SELECT warehouse_id FROM inventory_lot_balances WHERE lot_id=d.id UNION SELECT warehouse_id FROM inventory_lot_moves WHERE lot_id=d.id) warehouse_ids,ARRAY[d.product_id] product_ids,ARRAY[d.id] lot_ids,ARRAY[]::text[] journal_ids,NULL::text receipt_id FROM inventory_lots d WHERE d.id=? AND d.company_id=?"#,
    bind_count: 2,
    scope: "holding",
};
pub const RD_ATTACHMENT_IMAGE_TRANSIT: &str = "inventory_rd_attachment_image_transit";
const READ_ATTACHMENT_IMAGE_TRANSIT: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_IMAGE_TRANSIT,
    sql: r#"SELECT jsonb_build_object('transit',to_jsonb(d),'transfer',to_jsonb(t),'sourceLines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_transfer_lines child WHERE child.transfer_id=t.id),'lines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_transit_lines child WHERE child.transit_id=d.id),'events',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_transit_events child WHERE child.transit_id=d.id),'lots',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_transit_lots child WHERE EXISTS(SELECT 1 FROM inventory_transit_lines l WHERE l.id=child.transit_line_id AND l.transit_id=d.id)),'lotEvents',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_transit_lot_events child WHERE EXISTS(SELECT 1 FROM inventory_transit_events e WHERE e.id=child.event_id AND e.transit_id=d.id)))::text image,ARRAY[d.source_warehouse_id,d.target_warehouse_id] warehouse_ids,ARRAY(SELECT product_id FROM inventory_transit_lines WHERE transit_id=d.id ORDER BY product_id) product_ids,ARRAY(SELECT lot_id FROM inventory_transit_lots cl JOIN inventory_transit_lines l ON l.id=cl.transit_line_id WHERE l.transit_id=d.id) lot_ids,ARRAY(SELECT journal_id FROM inventory_transit_events WHERE transit_id=d.id AND journal_id IS NOT NULL) journal_ids,NULL::text receipt_id FROM inventory_transit d LEFT JOIN inventory_transfers t ON t.id=d.transfer_id AND t.company_id=d.company_id WHERE d.id=? AND d.company_id=?"#,
    bind_count: 2,
    scope: "holding",
};
pub const RD_ATTACHMENT_IMAGE_TRANSFER: &str = "inventory_rd_attachment_image_transfer";
const READ_ATTACHMENT_IMAGE_TRANSFER: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_IMAGE_TRANSFER,
    sql: r#"SELECT jsonb_build_object('transfer',to_jsonb(d),'lines',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_transfer_lines child WHERE child.transfer_id=d.id),'lots',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_transfer_lot_allocations child WHERE EXISTS(SELECT 1 FROM inventory_transfer_lines l WHERE l.id=child.transfer_line_id AND l.transfer_id=d.id)),'moves',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_transfer_moves child WHERE child.transfer_id=d.id),'decisions',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_transfer_decisions child WHERE child.transfer_id=d.id),'transit',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM inventory_transit child WHERE child.transfer_id=d.id AND child.company_id=d.company_id))::text image,ARRAY[d.source_warehouse_id,d.target_warehouse_id] warehouse_ids,ARRAY(SELECT product_id FROM inventory_transfer_lines WHERE transfer_id=d.id ORDER BY product_id) product_ids,ARRAY(SELECT lot_id FROM inventory_transfer_lot_allocations cl JOIN inventory_transfer_lines l ON l.id=cl.transfer_line_id WHERE l.transfer_id=d.id) lot_ids,ARRAY[]::text[] journal_ids,NULL::text receipt_id FROM inventory_transfers d WHERE d.id=? AND d.company_id=?"#,
    bind_count: 2,
    scope: "holding",
};

/// Native successors of the fixed readiness, record-existence, purchase-source
/// and commerce-lot reads. Every statement is owner-local and executes on the
/// caller's already-open unit with the retired binds.
pub const RD_SCHEMA_READY_INITIAL: &str = "inventory_rd_schema_ready_initial";
const READ_SCHEMA_READY_INITIAL: NativeStatement = NativeStatement {
    kind: RD_SCHEMA_READY_INITIAL,
    sql: "SELECT to_regclass('inventory_initial_physical_stock_sources') IS NOT NULL ready",
    bind_count: 0,
    scope: "holding",
};
pub const RD_SCHEMA_READY_MANUFACTURING: &str = "inventory_rd_schema_ready_manufacturing";
const READ_SCHEMA_READY_MANUFACTURING: NativeStatement = NativeStatement {
    kind: RD_SCHEMA_READY_MANUFACTURING,
    sql: "SELECT to_regclass('inventory_mfg_initial_physical_sources') IS NOT NULL ready",
    bind_count: 0,
    scope: "holding",
};
pub const RD_SCHEMA_READY_POS: &str = "inventory_rd_schema_ready_pos";
const READ_SCHEMA_READY_POS: NativeStatement = NativeStatement {
    kind: RD_SCHEMA_READY_POS,
    sql: "SELECT to_regclass('inventory_pos_initial_physical_sources') IS NOT NULL ready",
    bind_count: 0,
    scope: "holding",
};
pub const RD_TRANSFER_PURCHASE_SOURCE: &str = "inventory_rd_transfer_purchase_source";
const READ_TRANSFER_PURCHASE_SOURCE: NativeStatement = NativeStatement {
    kind: RD_TRANSFER_PURCHASE_SOURCE,
    sql: "SELECT id,company_id,source_branch_id,target_branch_id,source_warehouse_id,target_warehouse_id,source_warehouse_version,target_warehouse_version FROM inventory_transfers\n  WHERE id=? AND company_id=? AND (?::text IS NULL OR source_branch_id=? OR target_branch_id=?)",
    bind_count: 5,
    scope: "holding",
};
pub const RD_TRANSIT_PURCHASE_SOURCE: &str = "inventory_rd_transit_purchase_source";
const READ_TRANSIT_PURCHASE_SOURCE: NativeStatement = NativeStatement {
    kind: RD_TRANSIT_PURCHASE_SOURCE,
    sql: "SELECT d.id,d.company_id,d.source_branch_id,d.target_branch_id,d.source_warehouse_id,d.target_warehouse_id,d.transfer_id,d.chart_id,d.inventory_account_id,d.currency\n  FROM inventory_transit d JOIN inventory_transfers t ON t.id=d.transfer_id AND t.company_id=d.company_id\n  AND t.source_warehouse_id=d.source_warehouse_id AND t.target_warehouse_id=d.target_warehouse_id\n  AND t.source_branch_id=d.source_branch_id AND t.target_branch_id=d.target_branch_id AND t.delivery_mode='transit'\n  WHERE d.id=? AND d.company_id=? AND (?::text IS NULL OR d.source_branch_id=? OR d.target_branch_id=?)",
    bind_count: 5,
    scope: "holding",
};
pub const RD_RECORD_EXISTS_TRANSFER: &str = "inventory_rd_record_exists_transfer";
const READ_RECORD_EXISTS_TRANSFER: NativeStatement = NativeStatement {
    kind: RD_RECORD_EXISTS_TRANSFER,
    sql: "SELECT 1 FROM inventory_transfers WHERE id=?",
    bind_count: 1,
    scope: "holding",
};
pub const RD_RECORD_EXISTS_TRANSIT: &str = "inventory_rd_record_exists_transit";
const READ_RECORD_EXISTS_TRANSIT: NativeStatement = NativeStatement {
    kind: RD_RECORD_EXISTS_TRANSIT,
    sql: "SELECT 1 FROM inventory_transit WHERE id=?",
    bind_count: 1,
    scope: "holding",
};
pub const RD_RECORD_EXISTS_LANDED_COST: &str = "inventory_rd_record_exists_landed_cost";
const READ_RECORD_EXISTS_LANDED_COST: NativeStatement = NativeStatement {
    kind: RD_RECORD_EXISTS_LANDED_COST,
    sql: "SELECT 1 FROM inventory_landed_costs WHERE id=?",
    bind_count: 1,
    scope: "holding",
};
pub const RD_COMMERCE_LOT_RECORDS: &str = "inventory_rd_commerce_lot_records";
const READ_COMMERCE_LOT_RECORDS: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_LOT_RECORDS,
    sql: "SELECT DISTINCT l.id,l.version,l.lot_code,l.serial_number,l.status,p.sku,p.name FROM inventory_lots l JOIN inventory_lot_balances b ON b.lot_id=l.id JOIN (SELECT id,branch_id FROM commerce_warehouses) w ON w.id=b.warehouse_id JOIN (SELECT id,sku,name FROM commerce_products) p ON p.id=l.product_id WHERE l.company_id=? AND (?::text IS NULL OR w.branch_id=?) ORDER BY p.sku,l.lot_code NULLS LAST,l.serial_number NULLS LAST,l.id LIMIT 250",
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `commerce-page-sources` `stock` page
/// read. The owner plans this byte-identical fragment (Commerce product and
/// warehouse projections inlined); the caller splices the planned text into
/// its list-page wrapper and executes it on its own unit with the same three
/// scoped binds.
pub const RD_COMMERCE_STOCK_PAGE: &str = "inventory_rd_commerce_stock_page";
const SQL_RD_COMMERCE_STOCK_PAGE: &str = r#"SELECT s.*,s.warehouse_id||':'||s.product_id AS id,p.sku||':'||w.name AS page_key,
      COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0) reserved_milli,
      inventory_quarantined_quantity(s.warehouse_id,s.product_id) quarantined_milli,
      CASE WHEN inventory_quarantined_quantity(s.warehouse_id,s.product_id)>0 THEN 1 ELSE 0 END quality_held,
      COALESCE((SELECT SUM(tl.quantity_milli-tl.received_milli-tl.lost_milli) FROM inventory_transit t JOIN inventory_transit_lines tl ON tl.transit_id=t.id WHERE t.status='in_transit' AND t.target_warehouse_id=s.warehouse_id AND tl.product_id=s.product_id),0) in_transit_milli,
      p.sku,p.name,p.unit,p.tracking_mode,w.name warehouse_name FROM commerce_stock s JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=s.product_id JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id
      WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?)"#;
const READ_COMMERCE_STOCK_PAGE: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_STOCK_PAGE,
    sql: SQL_RD_COMMERCE_STOCK_PAGE,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `commerce-page-sources` `movements`
/// page read (the stock view's descending ledger companion). Same planning
/// contract as the stock page: byte-identical fragment, three scoped binds.
pub const RD_COMMERCE_MOVEMENTS_PAGE: &str = "inventory_rd_commerce_movements_page";
const SQL_RD_COMMERCE_MOVEMENTS_PAGE: &str = r#"SELECT m.*,m.created_at::text page_key,p.sku,w.name warehouse_name,m.source_number order_number,m.source_id order_id,m.movement_date fulfillment_date
        FROM inventory_ledger m JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=m.product_id JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=m.warehouse_id
        WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?)"#;
const READ_COMMERCE_MOVEMENTS_PAGE: NativeStatement = NativeStatement {
    kind: RD_COMMERCE_MOVEMENTS_PAGE,
    sql: SQL_RD_COMMERCE_MOVEMENTS_PAGE,
    bind_count: 3,
    scope: "holding",
};

/// Owner-owned caller-unit command-assertion conditions. A guard is a fixed
/// boolean condition, never a business write; the axum guard route wraps it in
/// the transaction-local `command_assertions` INSERT for the caller's key and
/// step and executes it on the caller's already-open unit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeGuardStatement {
    pub kind: &'static str,
    pub condition: &'static str,
    pub bind_count: usize,
}

pub const GUARD_COUNT_FILE_QUALITY_SOURCE: &str = "inventory_guard_count_file_quality_source";
pub const GUARD_COUNT_FILE_OWNER: &str = "inventory_guard_count_file_owner";
pub const GUARD_NO_LATER_LEDGER_MOVEMENT: &str = "inventory_guard_no_later_ledger_movement";
pub const GUARD_NO_LOT_BALANCE: &str = "inventory_guard_no_lot_balance";
pub const GUARD_LOT_BALANCE_TUPLE: &str = "inventory_guard_lot_balance_tuple";
pub const GUARD_COMMERCE_ORDER_LINE_AVAILABLE: &str =
    "inventory_guard_commerce_order_line_available";
pub const GUARD_TRANSFER_FILE_OWNER: &str = "inventory_guard_transfer_file_owner";
pub const GUARD_TRANSIT_FILE_OWNER: &str = "inventory_guard_transit_file_owner";
pub const GUARD_ATTACHMENT_OWNER_COUNTS: &str = "inventory_guard_attachment_owner_counts";
pub const GUARD_ATTACHMENT_OWNER_TRANSFERS: &str = "inventory_guard_attachment_owner_transfers";
pub const GUARD_ATTACHMENT_OWNER_TRANSFERS_TRANSIT_PARENT: &str =
    "inventory_guard_attachment_owner_transfers_transit_parent";
pub const GUARD_ATTACHMENT_OWNER_TRANSIT: &str = "inventory_guard_attachment_owner_transit";
pub const GUARD_ATTACHMENT_OWNER_LOTS: &str = "inventory_guard_attachment_owner_lots";
pub const GUARD_ATTACHMENT_OWNER_LANDED_COSTS: &str =
    "inventory_guard_attachment_owner_landed_costs";
pub const GUARD_COUNT_AUTHORITY: &str = "inventory_guard_count_authority";
pub const GUARD_TRANSFER_AUTHORITY: &str = "inventory_guard_transfer_authority";
pub const GUARD_TRANSIT_AUTHORITY: &str = "inventory_guard_transit_authority";
pub const GUARD_COUNT_FILE_INITIAL_SOURCE_DEV: &str =
    "inventory_guard_count_file_initial_source_dev";
pub const GUARD_COUNT_FILE_INITIAL_SOURCE_PROD: &str =
    "inventory_guard_count_file_initial_source_prod";
pub const GUARD_COUNT_FILE_SERVICE_SOURCE_DEV: &str =
    "inventory_guard_count_file_service_source_dev";
pub const GUARD_COUNT_FILE_SERVICE_SOURCE_PROD: &str =
    "inventory_guard_count_file_service_source_prod";
pub const GUARD_COUNT_FILE_POS_SOURCE_DEV: &str = "inventory_guard_count_file_pos_source_dev";
pub const GUARD_COUNT_FILE_POS_SOURCE_PROD: &str = "inventory_guard_count_file_pos_source_prod";
pub const GUARD_COUNT_FILE_MANUFACTURING_SOURCE_DEV: &str =
    "inventory_guard_count_file_manufacturing_source_dev";
pub const GUARD_COUNT_FILE_MANUFACTURING_SOURCE_PROD: &str =
    "inventory_guard_count_file_manufacturing_source_prod";

pub const INVENTORY_GUARD_LANDED_ATTACHMENT_SOURCE: &str =
    "inventory_guard_landed_attachment_source";
const GUARD_INVENTORY_GUARD_LANDED_ATTACHMENT_SOURCE: NativeGuardStatement = NativeGuardStatement {
    kind: INVENTORY_GUARD_LANDED_ATTACHMENT_SOURCE,
    condition: r#"EXISTS(SELECT 1 FROM (SELECT s.*,NULL::text department_id FROM (SELECT c.id,c.company_id,c.branch_id,receipt.warehouse_id,c.fulfillment_id,receipt.order_id,receipt.warehouse_active,
 jsonb_build_object('cost',to_jsonb(c)-'version'-'updated_at'-'status'-'approved_by'-'review_reason'-'journal_id','receipt',receipt.witness,'lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM inventory_landed_cost_lines line WHERE line.landed_cost_id=c.id),'[]'::jsonb),'lots',COALESCE((SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id) FROM inventory_landed_cost_lots lot JOIN inventory_landed_cost_lines line ON line.id=lot.landed_cost_line_id WHERE line.landed_cost_id=c.id),'[]'::jsonb)) witness
 FROM inventory_landed_costs c JOIN (SELECT f.id,o.id order_id,o.company_id,o.branch_id,o.warehouse_id,f.journal_id,w.status='active' warehouse_active,
 jsonb_build_object('receipt',jsonb_build_array(f.id,f.order_id,f.fulfillment_date,f.journal_id,f.created_at),'order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.kind,o.currency),'lines',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',fl.id,'orderLine',fl.order_line_id,'product',ol.product_id,'kind',ol.item_type,'quantity',fl.quantity_milli,'value',fl.value_minor,'lots',COALESCE((SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM inventory_fulfillment_lot_allocations a WHERE a.fulfillment_line_id=fl.id),'[]'::jsonb)) ORDER BY fl.id) FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id WHERE fl.fulfillment_id=f.id),'[]'::jsonb)) witness
 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id AND o.kind='purchase' JOIN commerce_warehouses w ON w.id=o.warehouse_id AND w.company_id=o.company_id AND w.branch_id=o.branch_id
 WHERE EXISTS(SELECT 1 FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.item_type<>'service' WHERE fl.fulfillment_id=f.id)) receipt ON receipt.id=c.fulfillment_id AND receipt.company_id=c.company_id AND receipt.branch_id=c.branch_id) s) landed_file_scope WHERE id=? AND company_id=? AND witness::text=? AND (?::text IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=landed_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=landed_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=landed_file_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=landed_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=landed_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=landed_file_scope.department_id)))"#,
    bind_count: 12,
};

const GUARDS: &[NativeGuardStatement] = &[
    NativeGuardStatement {
        kind: GUARD_COUNT_FILE_QUALITY_SOURCE,
        condition: concat!("(", count_attachment_quality_image_sql!(), ")=?"),
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_COUNT_FILE_OWNER,
        condition: concat!("(", count_attachment_image_sql!(), ")=?"),
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_NO_LATER_LEDGER_MOVEMENT,
        condition: "NOT EXISTS(SELECT 1 FROM inventory_ledger WHERE warehouse_id=? AND product_id=? AND movement_date>?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_NO_LOT_BALANCE,
        condition: "NOT EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=?)",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: GUARD_LOT_BALANCE_TUPLE,
        condition: "EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=? AND version=? AND quantity_milli=? AND value_minor=?)",
        bind_count: 5,
    },
    NativeGuardStatement {
        kind: GUARD_COMMERCE_ORDER_LINE_AVAILABLE,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps","item_type" FROM commerce_order_lines) l WHERE l.id=? AND l.quantity_milli-l.fulfilled_milli-COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE r.order_line_id=l.id),0)>=?)"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: GUARD_TRANSFER_FILE_OWNER,
        condition: r#"(SELECT (to_jsonb(transfer_file_source)-'version'-'updated_at')::text image FROM inventory_transfers transfer_file_source WHERE id=? AND company_id=?)=?"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_TRANSIT_FILE_OWNER,
        condition: r#"(SELECT (to_jsonb(transfer_file_source)-'version'-'updated_at')::text image FROM inventory_transit transfer_file_source WHERE id=? AND company_id=?)=?"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_ATTACHMENT_OWNER_COUNTS,
        condition: "EXISTS(SELECT 1 FROM inventory_counts WHERE id=? AND company_id=? AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_ATTACHMENT_OWNER_TRANSFERS,
        condition: "EXISTS(SELECT 1 FROM inventory_transfers WHERE id=? AND company_id=? AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_ATTACHMENT_OWNER_TRANSFERS_TRANSIT_PARENT,
        condition: "EXISTS(SELECT 1 FROM inventory_transfers t JOIN inventory_transit d ON d.transfer_id=t.id AND d.company_id=t.company_id WHERE t.id=? AND t.company_id=? AND t.version=? AND d.id=? AND d.version=? AND t.status='posted' AND t.delivery_mode='transit' AND d.status='awaiting_dispatch' AND d.approved_by=t.approved_by AND d.source_warehouse_id=t.source_warehouse_id AND d.target_warehouse_id=t.target_warehouse_id AND d.source_branch_id=t.source_branch_id AND d.target_branch_id=t.target_branch_id AND EXISTS(SELECT 1 FROM (SELECT d.company_id company_id,d.source_branch_id branch_id,NULL::text department_id UNION ALL SELECT d.company_id,d.target_branch_id,NULL::text) scope WHERE scope.company_id=d.company_id AND (?::text IS NULL OR scope.branch_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.version=? AND g.company_id=scope.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(g.role,g.company_id,'inventory.read') AND iam_role_allows(g.role,g.company_id,'inventory.prepare') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=scope.department_id))))",
        bind_count: 10,
    },
    NativeGuardStatement {
        kind: GUARD_ATTACHMENT_OWNER_TRANSIT,
        condition: "EXISTS(SELECT 1 FROM inventory_transit t WHERE t.id=? AND t.company_id=? AND t.version=? AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.version=? AND g.company_id=t.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(g.role,g.company_id,'inventory.read') AND iam_role_allows(g.role,g.company_id,'inventory.prepare') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id IN (t.source_branch_id,t.target_branch_id) OR g.scope_kind='department' AND g.scope_node_id=NULL::text)))",
        bind_count: 7,
    },
    NativeGuardStatement {
        kind: GUARD_ATTACHMENT_OWNER_LOTS,
        condition: "EXISTS(SELECT 1 FROM inventory_lots WHERE id=? AND company_id=? AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_ATTACHMENT_OWNER_LANDED_COSTS,
        condition: "EXISTS(SELECT 1 FROM inventory_landed_costs WHERE id=? AND company_id=? AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_COUNT_AUTHORITY,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,NULL::text department_id FROM inventory_counts) count_file_scope WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND ?::text IS NULL AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=count_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=count_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=count_file_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=count_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=count_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=count_file_scope.department_id))))"#,
        bind_count: 11,
    },
    NativeGuardStatement {
        kind: GUARD_TRANSFER_AUTHORITY,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT company_id,source_branch_id branch_id,NULL::text department_id FROM inventory_transfers WHERE id=? UNION ALL SELECT company_id,target_branch_id,NULL::text FROM inventory_transfers WHERE id=?) transfer_file_scope WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=transfer_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=transfer_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=transfer_file_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=transfer_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=transfer_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=transfer_file_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=transfer_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.transfer.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=transfer_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=transfer_file_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=transfer_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=transfer_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=transfer_file_scope.department_id))))"#,
        bind_count: 18,
    },
    NativeGuardStatement {
        kind: GUARD_TRANSIT_AUTHORITY,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT company_id,source_branch_id branch_id,NULL::text department_id FROM inventory_transit WHERE id=? UNION ALL SELECT company_id,target_branch_id,NULL::text FROM inventory_transit WHERE id=?) transfer_file_scope WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=transfer_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=transfer_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=transfer_file_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=transfer_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=transfer_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=transfer_file_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=transfer_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.transfer.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=transfer_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=transfer_file_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=transfer_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=transfer_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=transfer_file_scope.department_id))))"#,
        bind_count: 18,
    },
    NativeGuardStatement {
        kind: GUARD_COUNT_FILE_INITIAL_SOURCE_DEV,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_initialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupCommandId' AND goods.operation='commerce.sales-goods-posting-setup.initialize' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupRequestHash'
 WHERE jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'kind'='initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) initial_source WHERE initial_source.id=? AND initial_source.company_id=? AND initial_source.source_proof::text=? AND TRUE AND TRUE AND TRUE)"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_COUNT_FILE_INITIAL_SOURCE_PROD,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_initialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupCommandId' AND goods.operation='commerce.sales-goods-posting-setup.initialize' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupRequestHash'
 WHERE jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'kind'='initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) initial_source WHERE initial_source.id=? AND initial_source.company_id=? AND initial_source.source_proof::text=? AND FALSE AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=initial_source.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=initial_source.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)))"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_COUNT_FILE_SERVICE_SOURCE_DEV,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (SELECT receipt.command_id,receipt.record_id company_id,receipt.request_hash,receipt.result_json::jsonb->'_servicePartsPostingSetup' source_proof,receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping' mapping
 FROM command_receipts receipt WHERE to_regclass('commerce_service_parts_posting_sources') IS NOT NULL
 AND receipt.operation IN ('commerce.service-parts-posting-setup.initialize','commerce.service-parts-posting-setup.confirm-existing')
 AND receipt.authority_json::jsonb->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->>'id'=receipt.record_id AND receipt.result_json::jsonb->>'version'='1'
 AND receipt.result_json::jsonb->>'status'=CASE receipt.operation WHEN 'commerce.service-parts-posting-setup.initialize' THEN 'configured' ELSE 'confirmed-existing' END
 AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'kind'='service-parts-posting-setup' AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'commandId'=receipt.command_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping'->>'company_id'=receipt.record_id) goods ON goods.command_id=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'serviceSetupCommandId' AND goods.company_id=c.company_id AND goods.request_hash=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'serviceSetupRequestHash'
 AND goods.mapping->>'chart_id'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'chartId' AND goods.mapping->>'inventory_account_id'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'inventoryAccountId' AND goods.mapping->>'currency'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'currency' 
 WHERE to_regclass('inventory_service_initial_physical_sources') IS NOT NULL AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'_serviceInitialPhysicalStockCount') AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'kind'='service-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) service_source WHERE service_source.id=? AND service_source.company_id=? AND service_source.source_proof::text=? AND TRUE AND TRUE AND TRUE)"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_COUNT_FILE_SERVICE_SOURCE_PROD,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (SELECT receipt.command_id,receipt.record_id company_id,receipt.request_hash,receipt.result_json::jsonb->'_servicePartsPostingSetup' source_proof,receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping' mapping
 FROM command_receipts receipt WHERE to_regclass('commerce_service_parts_posting_sources') IS NOT NULL
 AND receipt.operation IN ('commerce.service-parts-posting-setup.initialize','commerce.service-parts-posting-setup.confirm-existing')
 AND receipt.authority_json::jsonb->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->>'id'=receipt.record_id AND receipt.result_json::jsonb->>'version'='1'
 AND receipt.result_json::jsonb->>'status'=CASE receipt.operation WHEN 'commerce.service-parts-posting-setup.initialize' THEN 'configured' ELSE 'confirmed-existing' END
 AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'kind'='service-parts-posting-setup' AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'commandId'=receipt.command_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping'->>'company_id'=receipt.record_id) goods ON goods.command_id=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'serviceSetupCommandId' AND goods.company_id=c.company_id AND goods.request_hash=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'serviceSetupRequestHash'
 AND goods.mapping->>'chart_id'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'chartId' AND goods.mapping->>'inventory_account_id'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'inventoryAccountId' AND goods.mapping->>'currency'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'currency' 
 WHERE to_regclass('inventory_service_initial_physical_sources') IS NOT NULL AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'_serviceInitialPhysicalStockCount') AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'kind'='service-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) service_source WHERE service_source.id=? AND service_source.company_id=? AND service_source.source_proof::text=? AND FALSE AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=service_source.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=service_source.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)))"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_COUNT_FILE_POS_SOURCE_DEV,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_posInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupCommandId' AND goods.record_id=c.company_id AND goods.operation='commerce.pos-posting-setup.initialize' AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupRequestHash'
 JOIN pos_receipts bootstrap ON bootstrap.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapReceiptId' AND bootstrap.company_id=c.company_id AND bootstrap.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapRequestHash'
 JOIN pos_audit bootstrap_audit ON bootstrap_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapAuditId' AND bootstrap_audit.company_id=c.company_id AND bootstrap_audit.record_id=c.company_id AND bootstrap_audit.operation='settings.bootstrap' AND bootstrap_audit.branch_id IS NULL AND bootstrap_audit.details_json::jsonb->'result'=bootstrap.result_json::jsonb AND bootstrap.result_json::jsonb->>'id'=c.company_id AND bootstrap.result_json::jsonb->>'warehouseId'=c.warehouse_id
 JOIN pos_receipts approval ON approval.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalReceiptId' AND approval.company_id=c.company_id AND approval.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalRequestHash'
 JOIN pos_audit approval_audit ON approval_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalAuditId' AND approval_audit.company_id=c.company_id AND approval_audit.record_id=c.company_id AND approval_audit.operation='accounting.approve' AND approval_audit.branch_id IS NULL AND approval_audit.actor_id<>bootstrap_audit.actor_id AND approval_audit.details_json::jsonb->'result'=approval.result_json::jsonb AND approval.result_json::jsonb->>'id'=c.company_id AND approval.result_json::jsonb->>'state'='approved'
 WHERE to_regclass('inventory_pos_initial_physical_sources') IS NOT NULL AND jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount')
 AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'kind'='pos-initial-physical-stock-count' AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'companyId'=c.company_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1' AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) pos_source WHERE pos_source.id=? AND pos_source.company_id=? AND pos_source.source_proof::text=? AND TRUE AND TRUE AND TRUE)"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_COUNT_FILE_POS_SOURCE_PROD,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_posInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupCommandId' AND goods.record_id=c.company_id AND goods.operation='commerce.pos-posting-setup.initialize' AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupRequestHash'
 JOIN pos_receipts bootstrap ON bootstrap.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapReceiptId' AND bootstrap.company_id=c.company_id AND bootstrap.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapRequestHash'
 JOIN pos_audit bootstrap_audit ON bootstrap_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapAuditId' AND bootstrap_audit.company_id=c.company_id AND bootstrap_audit.record_id=c.company_id AND bootstrap_audit.operation='settings.bootstrap' AND bootstrap_audit.branch_id IS NULL AND bootstrap_audit.details_json::jsonb->'result'=bootstrap.result_json::jsonb AND bootstrap.result_json::jsonb->>'id'=c.company_id AND bootstrap.result_json::jsonb->>'warehouseId'=c.warehouse_id
 JOIN pos_receipts approval ON approval.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalReceiptId' AND approval.company_id=c.company_id AND approval.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalRequestHash'
 JOIN pos_audit approval_audit ON approval_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalAuditId' AND approval_audit.company_id=c.company_id AND approval_audit.record_id=c.company_id AND approval_audit.operation='accounting.approve' AND approval_audit.branch_id IS NULL AND approval_audit.actor_id<>bootstrap_audit.actor_id AND approval_audit.details_json::jsonb->'result'=approval.result_json::jsonb AND approval.result_json::jsonb->>'id'=c.company_id AND approval.result_json::jsonb->>'state'='approved'
 WHERE to_regclass('inventory_pos_initial_physical_sources') IS NOT NULL AND jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount')
 AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'kind'='pos-initial-physical-stock-count' AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'companyId'=c.company_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1' AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) pos_source WHERE pos_source.id=? AND pos_source.company_id=? AND pos_source.source_proof::text=? AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_source.company_id AND f.module_id='pos' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_source.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_source.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)))"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_COUNT_FILE_MANUFACTURING_SOURCE_DEV,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (SELECT r.* FROM command_receipts r WHERE
 (r.operation='commerce.manufacturing-posting-setup.initialize' AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='configured' AND r.result_json::jsonb->>'version'='1' AND r.authority_json::jsonb->>'companyId'=r.record_id)
 OR (r.operation='commerce.manufacturing-posting-setup.confirm-existing' AND jsonb_exists(r.result_json::jsonb,'_manufacturingExistingPostingSetup')
 AND r.authority_json::jsonb->>'companyId'=r.record_id AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='confirmed-existing' AND r.result_json::jsonb->>'version'='1'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'kind'='manufacturing-existing-posting-setup'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'companyId'=r.record_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'confirmationCommandId'=r.command_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'company_id'=r.record_id)) goods ON goods.command_id=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupCommandId' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupRequestHash'
 AND (goods.operation='commerce.manufacturing-posting-setup.initialize' OR goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'chart_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'chartId' AND goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'inventory_account_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'inventoryAccountId')
 WHERE NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'kind'='manufacturing-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) manufacturing_source WHERE manufacturing_source.id=? AND manufacturing_source.company_id=? AND manufacturing_source.source_proof::text=? AND TRUE AND TRUE AND TRUE)"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_COUNT_FILE_MANUFACTURING_SOURCE_PROD,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (SELECT r.* FROM command_receipts r WHERE
 (r.operation='commerce.manufacturing-posting-setup.initialize' AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='configured' AND r.result_json::jsonb->>'version'='1' AND r.authority_json::jsonb->>'companyId'=r.record_id)
 OR (r.operation='commerce.manufacturing-posting-setup.confirm-existing' AND jsonb_exists(r.result_json::jsonb,'_manufacturingExistingPostingSetup')
 AND r.authority_json::jsonb->>'companyId'=r.record_id AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='confirmed-existing' AND r.result_json::jsonb->>'version'='1'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'kind'='manufacturing-existing-posting-setup'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'companyId'=r.record_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'confirmationCommandId'=r.command_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'company_id'=r.record_id)) goods ON goods.command_id=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupCommandId' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupRequestHash'
 AND (goods.operation='commerce.manufacturing-posting-setup.initialize' OR goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'chart_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'chartId' AND goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'inventory_account_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'inventoryAccountId')
 WHERE NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'kind'='manufacturing-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) manufacturing_source WHERE manufacturing_source.id=? AND manufacturing_source.company_id=? AND manufacturing_source.source_proof::text=? AND FALSE AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=manufacturing_source.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=manufacturing_source.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)))"#,
        bind_count: 3,
    },
    GUARD_INVENTORY_GUARD_LANDED_ATTACHMENT_SOURCE,
];

pub fn guard_statement(kind: &str) -> Option<&'static NativeGuardStatement> {
    GUARDS.iter().find(|guard| guard.kind == kind)
}

/// Owner-owned caller-unit lock statements. The axum lock route returns the
/// fixed statement; the caller executes it on its already-open unit, so the
/// lock and every scoped lease stay in the caller's transaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeLockStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

pub const LOCK_COMPANY_PACKAGE_GRANTS: &str = "inventory_lock_company_package_grants";
pub const LOCK_COUNT_SOURCE_RECEIPTS: &str = "inventory_lock_count_source_receipts";
pub const LOCK_COUNT_SOURCE_INVENTORY: &str = "inventory_lock_count_source_inventory";
pub const LOCK_COUNT_SOURCE_INVENTORY_LEDGER: &str = "inventory_lock_count_source_inventory_ledger";
pub const LOCK_ATTACHMENT_READ_SOURCES: &str = "inventory_lock_attachment_read_sources";
pub const LOCK_MANUFACTURING_PACKAGE_OBLIGATIONS: &str =
    "inventory_lock_manufacturing_package_obligations";
pub const LOCK_POS_PACKAGE_OBLIGATIONS: &str = "inventory_lock_pos_package_obligations";
pub const LOCK_SALES_PACKAGE_OBLIGATIONS: &str = "inventory_lock_sales_package_obligations";
pub const LOCK_SUPPLY_PACKAGE_OBLIGATIONS: &str = "inventory_lock_supply_package_obligations";
pub const LOCK_PMS_PACKAGE_OBLIGATIONS: &str = "inventory_lock_pms_package_obligations";
pub const LOCK_HOSPITALITY_STOCK: &str = "inventory_lock_hospitality_stock";
pub const LOCK_COUNT_ATTACHMENT_COUNT: &str = "inventory_lock_count_attachment_count";
pub const LOCK_TRANSFER_ATTACHMENT_TRANSFER: &str = "inventory_lock_transfer_attachment_transfer";
pub const LOCK_TRANSFER_ATTACHMENT_TRANSIT: &str = "inventory_lock_transfer_attachment_transit";
pub const LOCK_ASSIGNMENT_ROW: &str = "inventory_lock_assignment_row";
pub const INVENTORY_LOCK_COMMERCE_ATTACHMENT_STOCK_SOURCES: &str =
    "inventory_lock_commerce_attachment_stock_sources";
pub const INVENTORY_LOCK_COMMERCE_OWNER_STOCK_SOURCES: &str =
    "inventory_lock_commerce_owner_stock_sources";
pub const INVENTORY_LOCK_COMMERCE_OWNER_MOVEMENT_SOURCES: &str =
    "inventory_lock_commerce_owner_movement_sources";
pub const INVENTORY_LOCK_FINANCE_TRANSFER_SOURCES: &str = "inventory_lock_finance_transfer_sources";
pub const INVENTORY_LOCK_LANDED_COST_SOURCES: &str = "inventory_lock_landed_cost_sources";
pub const INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES: &str =
    "inventory_lock_maintenance_settlement_sources";
pub const INVENTORY_LOCK_POSTING_STOCK_SOURCES: &str = "inventory_lock_posting_stock_sources";

const LOCKS: &[NativeLockStatement] = &[
    NativeLockStatement {
        kind: LOCK_COMPANY_PACKAGE_GRANTS,
        sql: "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: LOCK_COUNT_SOURCE_RECEIPTS,
        sql: "LOCK TABLE command_receipts IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: LOCK_COUNT_SOURCE_INVENTORY,
        sql: "LOCK TABLE inventory_counts,inventory_count_lines,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves,inventory_lots,inventory_lot_balances,inventory_lot_moves,inventory_order_reservations,inventory_quality_holds IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: LOCK_COUNT_SOURCE_INVENTORY_LEDGER,
        sql: "LOCK TABLE inventory_ledger,inventory_counts,inventory_count_lines,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves,inventory_lots,inventory_lot_balances,inventory_lot_moves,inventory_order_reservations,inventory_quality_holds IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: LOCK_ATTACHMENT_READ_SOURCES,
        sql: "LOCK TABLE inventory_counts,inventory_count_lines,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves,inventory_transfers,inventory_transfer_lines,inventory_transfer_lot_allocations,inventory_transfer_decisions,inventory_transfer_moves,inventory_transit,inventory_transit_lines,inventory_transit_events,inventory_transit_lots,inventory_transit_lot_events,inventory_landed_costs,inventory_landed_cost_lines,inventory_landed_cost_lots,inventory_landed_cost_events,inventory_landed_cost_moves,inventory_lots,inventory_lot_balances,inventory_lot_moves,inventory_fulfillment_lot_allocations IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: LOCK_MANUFACTURING_PACKAGE_OBLIGATIONS,
        sql: "LOCK TABLE command_receipts,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves,commerce_stock,inventory_lots,inventory_lot_balances,inventory_counts,inventory_count_lines,inventory_transfers,inventory_transfer_lines,inventory_transit,inventory_transit_lines,inventory_transit_events,inventory_landed_costs,inventory_landed_cost_lines IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: LOCK_POS_PACKAGE_OBLIGATIONS,
        sql: "LOCK TABLE command_receipts,pos_receipts,pos_audit,commerce_stock,inventory_counts,inventory_count_lines,inventory_count_decisions,inventory_adjustment_moves,inventory_transfers,inventory_transfer_lines,inventory_transit,inventory_transit_lines,inventory_transit_events,inventory_landed_costs,inventory_landed_cost_lines IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: LOCK_SALES_PACKAGE_OBLIGATIONS,
        sql: "LOCK TABLE inventory_order_reservations,inventory_lots,inventory_lot_balances,inventory_lot_moves,inventory_fulfillment_lot_allocations,inventory_counts,inventory_count_lines,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves,command_receipts IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: LOCK_SUPPLY_PACKAGE_OBLIGATIONS,
        sql: "LOCK TABLE commerce_stock,commerce_warehouses,inventory_lots,inventory_lot_balances,
 inventory_counts,inventory_count_lines,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves,
 inventory_transfers,inventory_transfer_lines,inventory_transfer_decisions,inventory_transfer_moves,inventory_transfer_lot_allocations,
 inventory_transit,inventory_transit_lines,inventory_transit_events,inventory_transit_lots,inventory_transit_lot_events,
 inventory_landed_costs,inventory_landed_cost_lines,inventory_landed_cost_lots,inventory_landed_cost_events,inventory_landed_cost_moves,command_receipts IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: LOCK_PMS_PACKAGE_OBLIGATIONS,
        sql: "LOCK TABLE commerce_stock,inventory_counts,inventory_count_lines,inventory_transfers,inventory_transfer_lines,inventory_transit,inventory_transit_lines,inventory_transit_events,inventory_landed_costs,inventory_landed_cost_lines IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: LOCK_HOSPITALITY_STOCK,
        sql: "LOCK TABLE commerce_stock IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: LOCK_COUNT_ATTACHMENT_COUNT,
        sql: "SELECT id FROM inventory_counts WHERE id=? AND company_id=? FOR SHARE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: LOCK_TRANSFER_ATTACHMENT_TRANSFER,
        sql: "SELECT id FROM inventory_transfers WHERE id=? AND company_id=? FOR SHARE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: LOCK_TRANSFER_ATTACHMENT_TRANSIT,
        sql: "SELECT id FROM inventory_transit WHERE id=? AND company_id=? FOR SHARE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: LOCK_ASSIGNMENT_ROW,
        sql: "SELECT id FROM assignments WHERE id=? AND company_id=? FOR SHARE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: INVENTORY_LOCK_COMMERCE_ATTACHMENT_STOCK_SOURCES,
        sql: "LOCK TABLE inventory_order_reservations,inventory_fulfillment_lot_allocations,inventory_lots,inventory_lot_balances IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: INVENTORY_LOCK_COMMERCE_OWNER_STOCK_SOURCES,
        sql: "LOCK TABLE inventory_order_reservations,inventory_lots,inventory_lot_balances,inventory_lot_moves,inventory_fulfillment_lot_allocations IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: INVENTORY_LOCK_COMMERCE_OWNER_MOVEMENT_SOURCES,
        sql: "LOCK TABLE inventory_counts,inventory_adjustment_moves,inventory_transfers,inventory_transfer_moves,inventory_transit,inventory_transit_lines,inventory_transit_events IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: INVENTORY_LOCK_FINANCE_TRANSFER_SOURCES,
        sql: "LOCK TABLE inventory_transfers,inventory_transit,inventory_transit_lines,inventory_transit_events IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: INVENTORY_LOCK_LANDED_COST_SOURCES,
        sql: "LOCK TABLE inventory_landed_costs,inventory_landed_cost_lines,inventory_landed_cost_lots,inventory_landed_cost_events IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES,
        sql: "LOCK TABLE operational_inventory_consumptions,operational_inventory_consumption_lots,inventory_lots,inventory_lot_moves,commerce_products,commerce_warehouses IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: INVENTORY_LOCK_POSTING_STOCK_SOURCES,
        sql: "LOCK TABLE inventory_counts,inventory_ledger,inventory_lot_balances IN SHARE MODE",
        bind_count: 0,
    },
];

pub fn lock_statement(kind: &str) -> Option<&'static NativeLockStatement> {
    LOCKS.iter().find(|lock| lock.kind == kind)
}

pub fn is_read(kind: &str) -> bool {
    matches!(
        kind,
        RD_POS_STARTUP_INVENTORY_STATE
            | RD_WORKFLOW_DOCUMENT_STOCK_COUNT
            | RD_WORKFLOW_DOCUMENT_TRANSFER
            | RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT
            | RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER
            | RD_LEDGER_SUPPLEMENT_ROWS
            | RD_LOT_BALANCE_SUPPLEMENT_ROWS
            | RD_LEDGER_SUPPLEMENT_ROW
            | RD_LOT_SUPPLEMENT_ROW
            | RD_STOCK_SUPPLEMENT_ROW
            | RD_STOCK_COUNT_ROW
            | RD_COUNT_SOURCE_ROW
            | RD_SERVICE_INITIAL_COUNT_ROW
            | RD_COUNT_STATUS
            | RD_SERVICE_COUNT_PERSISTED
            | RD_PURCHASE_REPLAY
            | RD_COMMAND_REPLAY
            | RD_LOT_BALANCE_VERSION
            | RD_TRANSFER_STATUS
            | RD_STOCK_COUNT_DELTAS
            | RD_ACTIVE_RESERVATIONS_TOTAL
            | RD_LEDGER_MOVEMENT_AFTER
            | RD_ATTACHMENT_OPERATIONAL_TRANSFER
            | RD_TRANSIT_ATTACHMENT_DESCRIPTOR
            | RD_ATTACHMENT_DESCRIPTOR_LANDED_COST
            | RD_ATTACHMENT_DESCRIPTOR_STOCK_COUNT
            | RD_ATTACHMENT_DESCRIPTOR_TRANSFER
            | RD_ATTACHMENT_DESCRIPTOR_TRANSIT
            | RD_ATTACHMENT_DESCRIPTOR_LOT
            | RD_COMMERCE_ATTACHMENT_STOCK_IMAGE
            | RD_IN_TRANSIT_CURRENCY_TOTALS
            | RD_FULFILLMENT_LOT_ALLOCATION
            | RD_ORDER_RESERVATIONS_BY_LINE
            | RD_LOT_BALANCE_BY_LOT_WAREHOUSE
            | RD_TRANSIT_EVENTS_WITH_RESOLUTION
            | RD_POSTED_TRANSIT_TRANSFER
            | RD_TRANSFER_BY_ID
            | RD_TRANSIT_DISPATCH_LINES
            | RD_LANDED_COST_DETAIL_LINES
            | RD_LANDED_COST_DETAIL_LOTS
            | RD_LANDED_COST_DETAIL_EVENTS
            | RD_TRANSIT_DETAIL_LOTS
            | RD_SELECTABLE_TRANSIT_LOTS
            | RD_COUNT_ATTACHMENT_IMAGE
            | RD_COUNT_ATTACHMENT_QUALITY_IMAGE
            | RD_ATTACHMENT_QUALITY_IMAGE
            | RD_ATTACHMENT_LOT_IMAGE
            | RD_ATTACHMENT_MANUFACTURING_COUNT_IMAGE
            | RD_STOCK_HISTORY_EXISTS
            | RD_COUNT_RECORD_EXISTS
            | RD_COUNT_MARKED_EXISTS
            | RD_INITIAL_COUNT_SOURCE_PROOF
            | RD_POS_COUNT_SOURCE_PROOF
            | RD_MANUFACTURING_COUNT_SOURCE_IMAGE
            | RD_MANUFACTURING_COUNT_SOURCE_PROOF
            | INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT
            | INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT
            | INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT
            | INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT
            | INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE
            | INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE
            | INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE
            | INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE
            | INVENTORY_RD_COUNT_HISTORY_LIST_CONTEXTLESS
            | INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT
            | INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT
            | INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE
            | INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE
            | INVENTORY_RD_COUNT_INITIAL_DESTINATIONS
            | INVENTORY_RD_TRANSIT_SCOPED
            | INVENTORY_RD_TRANSIT_LIST
            | INVENTORY_RD_TRANSIT_LINES
            | INVENTORY_RD_LANDED_ATTACHMENT_IMAGE
            | INVENTORY_RD_LANDED_SOURCE
            | INVENTORY_RD_QUALITY_COUNT_SOURCE
            | INVENTORY_RD_QUALITY_PRODUCT_ENTRY
            | INVENTORY_RD_POS_COUNT_SOURCE_IMAGE
            | INVENTORY_RD_INITIAL_ENTRY_INITIAL_HISTORY
            | INVENTORY_RD_INITIAL_ENTRY_INITIAL_NEW
            | INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_HISTORY
            | INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_NEW
            | INVENTORY_RD_INITIAL_ENTRY_POS_HISTORY
            | INVENTORY_RD_INITIAL_ENTRY_POS_NEW
            | INVENTORY_RD_INITIAL_ENTRY_SERVICE_HISTORY
            | INVENTORY_RD_INITIAL_ENTRY_SERVICE_NEW
            | INVENTORY_RD_COUNT_SCOPE_ALLOWED
            | INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED
            | INVENTORY_RD_TRANSFER_SCOPE_ALLOWED
            | RD_SERVICE_COUNT_SOURCE_PROOF
            | RD_SERVICE_COUNT_SOURCE_IMAGE
            | RD_COUNT_SCOPED
            | RD_COUNT_LINES
            | RD_COUNT_DECISIONS
            | RD_COMMERCE_STOCK_RESERVATIONS
            | RD_COMMERCE_LEDGER_HEAD
            | RD_COMMERCE_ORDER_LINE_STOCK
            | RD_COMMERCE_ORDER_RESERVATIONS
            | RD_COMMERCE_LOT_AVAILABILITY
            | RD_COMMERCE_QUALITY_HOLD_LINES
            | RD_TRANSFER_OPTION_LOTS
            | RD_TRANSFER_DETAIL_LINES
            | RD_TRANSFER_DETAIL_ALLOCATIONS
            | RD_TRANSFER_DETAIL_DECISIONS
            | RD_EXECUTIVE_AVAILABLE_STOCK_POINT
            | RD_EXECUTIVE_INVENTORY_SHORTAGE_POINT
            | RD_EXECUTIVE_STOCKED_LOCATION_POINT
            | RD_EXECUTIVE_INVENTORY_MOVEMENT_POINT
            | RD_COMMERCE_RETURN_ALLOCATIONS_RETURNED
            | RD_COMMERCE_RETURN_ALLOCATIONS_ORDER
            | RD_COMMERCE_RETURN_ALLOCATIONS_LINE
            | RD_PRODUCTION_AVAILABLE_MATERIAL_LOTS
            | RD_TRANSFER_ATTACHMENT_IMAGE
            | RD_TRANSIT_ATTACHMENT_IMAGE
            | RD_ATTACHMENT_IMAGE_STOCK_COUNT
            | RD_ATTACHMENT_IMAGE_LANDED_COST
            | RD_ATTACHMENT_IMAGE_LOT
            | RD_ATTACHMENT_IMAGE_TRANSIT
            | RD_ATTACHMENT_IMAGE_TRANSFER
            | RD_SCHEMA_READY_INITIAL
            | RD_SCHEMA_READY_MANUFACTURING
            | RD_SCHEMA_READY_POS
            | RD_TRANSFER_PURCHASE_SOURCE
            | RD_TRANSIT_PURCHASE_SOURCE
            | RD_RECORD_EXISTS_TRANSFER
            | RD_RECORD_EXISTS_TRANSIT
            | RD_RECORD_EXISTS_LANDED_COST
            | RD_COMMERCE_LOT_RECORDS
            | RD_COMMERCE_STOCK_PAGE
            | RD_COMMERCE_MOVEMENTS_PAGE
    )
}

const READ_RD_EXECUTIVE_AVAILABLE_STOCK_SEARCH: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_AVAILABLE_STOCK_SEARCH,
    sql: r#"SELECT * FROM (WITH reservations AS (
    SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli
    FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  )
  SELECT w.id warehouse_id,p.id product_id,p.sku,p.name product_name,p.unit,w.name warehouse_name,
    s.quantity_milli::text on_hand_milli,COALESCE(r.quantity_milli,0)::text reserved_milli,
    inventory_quarantined_quantity(w.id,p.id)::text quarantined_milli,
    GREATEST(s.quantity_milli::numeric-GREATEST(COALESCE(r.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0)::text available_milli,
    s.version stock_version
  FROM commerce_stock s JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id AND w.company_id=$1 AND w.status='active'
  JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=s.product_id AND p.company_id=w.company_id AND p.status='active'
  LEFT JOIN reservations r ON r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id
  WHERE ($2::text IS NULL OR w.branch_id=$3)) stock WHERE available_milli::numeric>0 AND ($4::text IS NULL OR position(lower($5) in lower(sku))>0 OR position(lower($6) in lower(product_name))>0 OR position(lower($7) in lower(warehouse_name))>0) AND ($8::text IS NULL OR (warehouse_id,product_id)>($9::text,$10::text)) ORDER BY warehouse_id,product_id LIMIT $11"#,
    bind_count: 11,
    scope: "holding",
};
const READ_RD_EXECUTIVE_INVENTORY_SHORTAGE_SEARCH: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_INVENTORY_SHORTAGE_SEARCH,
    sql: r#"SELECT * FROM (WITH reservations AS (
  SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli
  FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  )
  SELECT w.id warehouse_id,p.id product_id,p.sku,p.name product_name,p.unit,w.name warehouse_name,
    COALESCE(s.quantity_milli,0)::text on_hand_milli,COALESCE(r.quantity_milli,0)::text reserved_milli,
    inventory_quarantined_quantity(w.id,p.id)::text quarantined_milli,
    GREATEST(COALESCE(s.quantity_milli,0)::numeric-GREATEST(COALESCE(r.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0)::text available_milli,
    policy.current_reorder_point_milli::text approved_reorder_point_milli,policy.version policy_version,COALESCE(s.version,0) stock_version
  FROM inventory_reorder_policies policy
  JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=policy.warehouse_id AND w.company_id=policy.company_id AND w.status='active'
  JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=policy.product_id AND p.company_id=policy.company_id AND p.status='active'
  LEFT JOIN commerce_stock s ON s.warehouse_id=w.id AND s.product_id=p.id
  LEFT JOIN reservations r ON r.warehouse_id=w.id AND r.product_id=p.id
  WHERE policy.company_id=$1 AND policy.current_reorder_point_milli IS NOT NULL AND policy.retired_at IS NULL
    AND ($2::text IS NULL OR w.branch_id=$3)) shortages WHERE available_milli::numeric<approved_reorder_point_milli::numeric AND ($4::text IS NULL OR position(lower($5) in lower(sku))>0 OR position(lower($6) in lower(product_name))>0 OR position(lower($7) in lower(warehouse_name))>0) AND ($8::text IS NULL OR (warehouse_id,product_id)>($9::text,$10::text)) ORDER BY warehouse_id,product_id LIMIT $11"#,
    bind_count: 11,
    scope: "holding",
};
const READ_RD_EXECUTIVE_STOCKED_LOCATION_SEARCH: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_STOCKED_LOCATION_SEARCH,
    sql: r#"SELECT * FROM (WITH reservations AS (
    SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli
    FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  )
  SELECT w.id warehouse_id,p.id product_id,p.sku,p.name product_name,p.unit,w.name warehouse_name,
    s.quantity_milli::text on_hand_milli,COALESCE(r.quantity_milli,0)::text reserved_milli,
    inventory_quarantined_quantity(w.id,p.id)::text quarantined_milli,
    GREATEST(s.quantity_milli::numeric-GREATEST(COALESCE(r.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0)::text available_milli,
    s.version stock_version
  FROM commerce_stock s JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id AND w.company_id=$1
  JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=s.product_id AND p.company_id=w.company_id
  LEFT JOIN reservations r ON r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id
  WHERE s.quantity_milli>0) stock WHERE on_hand_milli::numeric>0 AND ($2::text IS NULL OR position(lower($3) in lower(sku))>0 OR position(lower($4) in lower(product_name))>0 OR position(lower($5) in lower(warehouse_name))>0) AND ($6::text IS NULL OR (warehouse_id,product_id)>($7::text,$8::text)) ORDER BY warehouse_id,product_id LIMIT $9"#,
    bind_count: 9,
    scope: "holding",
};
const READ_RD_EXECUTIVE_INVENTORY_MOVEMENT_SEARCH: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_INVENTORY_MOVEMENT_SEARCH,
    sql: r#"SELECT l.id,l.source_type,l.source_id,l.source_number,l.movement_date,l.quantity_milli::text quantity_milli,p.unit,p.sku,p.name product_name,w.id warehouse_id,w.name warehouse_name
    FROM inventory_ledger l JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=l.warehouse_id JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=l.product_id AND p.company_id=w.company_id
    WHERE w.company_id=$1 AND ($2::text IS NULL OR w.branch_id=$3) AND l.movement_date BETWEEN $4 AND $5 AND l.quantity_milli<>0 AND ($6::text IS NULL OR position(lower($7) in lower(p.sku))>0 OR position(lower($8) in lower(p.name))>0 OR position(lower($9) in lower(w.name))>0 OR position(lower($10) in lower(l.source_number))>0 OR position(lower($11) in lower(l.source_type))>0) AND ($12::text IS NULL OR (l.movement_date,l.id)<($13::text,$14::text)) ORDER BY l.movement_date DESC,l.id DESC LIMIT $15"#,
    bind_count: 15,
    scope: "holding",
};

/// Native successor of the hospitality addon obligation read `inventory_rd_hospitality_addon_pos_restaurant`.
pub const RD_HOSPITALITY_ADDON_POS_RESTAURANT: &str =
    "inventory_rd_hospitality_addon_pos_restaurant";
const SQL_READ_HOSPITALITY_ADDON_POS_RESTAURANT: &str = r#"WITH scope AS (SELECT ?::text company_id,?::text package_id)
    SELECT 'reservation' kind,concat(r.fulfillment_id,':',r.warehouse_id,':',r.product_id) id,r.version,r.quantity_milli amount,true pending FROM (SELECT f.package_id,f.company_id,r.fulfillment_id,r.warehouse_id,r.product_id,r.quantity_milli,f.version FROM pos_reservations r JOIN (SELECT DISTINCT s.package_id,f.company_id,f.id,f.version,f.state,f.kind,f.cost_minor,f.quantity_milli,f.currency,f.accounts_json FROM (SELECT 'pos-restaurant'::text package_id,s.* FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id AND r.company_id=s.company_id
  WHERE s.service_mode IN ('dine_in','takeaway') OR r.mode='restaurant' OR EXISTS(SELECT 1 FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id AND f.company_id=s.company_id WHERE l.sale_id=s.id AND f.kind='recipe')) s JOIN pos_lines l ON l.sale_id=s.id JOIN pos_fulfillments f ON f.id=l.fulfillment_id AND f.company_id=s.company_id) f ON f.id=r.fulfillment_id) r,scope WHERE r.company_id=scope.company_id AND r.package_id=scope.package_id
    UNION ALL SELECT 'movement',m.id,COALESCE(s.version,0),m.value_minor,s.warehouse_id IS NULL OR w.id IS NULL OR p.id IS NULL OR s.quantity_milli<0 OR s.value_minor<0 OR (m.kind IN ('sale','kitchen') AND (m.quantity_milli>=0 OR m.value_minor>0)) OR (m.kind='return' AND (m.quantity_milli<=0 OR m.value_minor<0))
      FROM (SELECT f.package_id,m.* FROM pos_stock_moves m JOIN (SELECT DISTINCT s.package_id,f.company_id,f.id,f.version,f.state,f.kind,f.cost_minor,f.quantity_milli,f.currency,f.accounts_json FROM (SELECT 'pos-restaurant'::text package_id,s.* FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id AND r.company_id=s.company_id
  WHERE s.service_mode IN ('dine_in','takeaway') OR r.mode='restaurant' OR EXISTS(SELECT 1 FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id AND f.company_id=s.company_id WHERE l.sale_id=s.id AND f.kind='recipe')) s JOIN pos_lines l ON l.sale_id=s.id JOIN pos_fulfillments f ON f.id=l.fulfillment_id AND f.company_id=s.company_id) f ON f.id=m.fulfillment_id AND f.company_id=m.company_id) m LEFT JOIN commerce_stock s ON s.warehouse_id=m.warehouse_id AND s.product_id=m.product_id LEFT JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=m.warehouse_id AND w.company_id=m.company_id LEFT JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=m.product_id AND p.company_id=m.company_id,scope WHERE m.company_id=scope.company_id AND m.package_id=scope.package_id
    UNION ALL SELECT 'consumption',f.id,f.version,f.cost_minor,true FROM (SELECT DISTINCT s.package_id,f.company_id,f.id,f.version,f.state,f.kind,f.cost_minor,f.quantity_milli,f.currency,f.accounts_json FROM (SELECT 'pos-restaurant'::text package_id,s.* FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id AND r.company_id=s.company_id
  WHERE s.service_mode IN ('dine_in','takeaway') OR r.mode='restaurant' OR EXISTS(SELECT 1 FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id AND f.company_id=s.company_id WHERE l.sale_id=s.id AND f.kind='recipe')) s JOIN pos_lines l ON l.sale_id=s.id JOIN pos_fulfillments f ON f.id=l.fulfillment_id AND f.company_id=s.company_id) f,scope WHERE f.company_id=scope.company_id AND f.package_id=scope.package_id AND (
      f.kind='stock' AND f.state='delivered' OR f.kind='recipe' AND f.state IN ('preparing','ready','delivered'))
      AND NOT EXISTS(SELECT 1 FROM (SELECT f.package_id,m.* FROM pos_stock_moves m JOIN (SELECT DISTINCT s.package_id,f.company_id,f.id,f.version,f.state,f.kind,f.cost_minor,f.quantity_milli,f.currency,f.accounts_json FROM (SELECT 'pos-restaurant'::text package_id,s.* FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id AND r.company_id=s.company_id
  WHERE s.service_mode IN ('dine_in','takeaway') OR r.mode='restaurant' OR EXISTS(SELECT 1 FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id AND f.company_id=s.company_id WHERE l.sale_id=s.id AND f.kind='recipe')) s JOIN pos_lines l ON l.sale_id=s.id JOIN pos_fulfillments f ON f.id=l.fulfillment_id AND f.company_id=s.company_id) f ON f.id=m.fulfillment_id AND f.company_id=m.company_id) m WHERE m.company_id=f.company_id AND m.package_id=f.package_id AND m.fulfillment_id=f.id AND m.kind IN ('sale','kitchen'))
    ORDER BY kind,id"#;
const READ_HOSPITALITY_ADDON_POS_RESTAURANT: NativeStatement = NativeStatement {
    kind: RD_HOSPITALITY_ADDON_POS_RESTAURANT,
    sql: SQL_READ_HOSPITALITY_ADDON_POS_RESTAURANT,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the hospitality addon obligation read `inventory_rd_hospitality_addon_pos_hotel`.
pub const RD_HOSPITALITY_ADDON_POS_HOTEL: &str = "inventory_rd_hospitality_addon_pos_hotel";
const SQL_READ_HOSPITALITY_ADDON_POS_HOTEL: &str = r#"WITH scope AS (SELECT ?::text company_id,?::text package_id)
    SELECT 'reservation' kind,concat(r.fulfillment_id,':',r.warehouse_id,':',r.product_id) id,r.version,r.quantity_milli amount,true pending FROM (SELECT f.package_id,f.company_id,r.fulfillment_id,r.warehouse_id,r.product_id,r.quantity_milli,f.version FROM pos_reservations r JOIN (SELECT DISTINCT s.package_id,f.company_id,f.id,f.version,f.state,f.kind,f.cost_minor,f.quantity_milli,f.currency,f.accounts_json FROM (SELECT 'pos-hotel-charge'::text package_id,s.* FROM pos_sales s WHERE EXISTS(
    SELECT 1 FROM (SELECT p.company_id,s.property_id,s.source_key FROM pms_sources s JOIN pms_properties p ON p.id=s.property_id WHERE s.source_key LIKE 'pos:%') source JOIN (SELECT id,company_id,branch_id,config_json FROM pms_properties) p ON p.id=source.property_id AND p.company_id=source.company_id
    WHERE source.company_id=s.company_id AND p.branch_id=s.branch_id AND source.source_key='pos:'||s.id||':'||s.id)
    OR EXISTS(SELECT 1 FROM pos_room_charge_reversal_requests request WHERE request.company_id=s.company_id AND request.sale_id=s.id)) s JOIN pos_lines l ON l.sale_id=s.id JOIN pos_fulfillments f ON f.id=l.fulfillment_id AND f.company_id=s.company_id) f ON f.id=r.fulfillment_id) r,scope WHERE r.company_id=scope.company_id AND r.package_id=scope.package_id
    UNION ALL SELECT 'movement',m.id,COALESCE(s.version,0),m.value_minor,s.warehouse_id IS NULL OR w.id IS NULL OR p.id IS NULL OR s.quantity_milli<0 OR s.value_minor<0 OR (m.kind IN ('sale','kitchen') AND (m.quantity_milli>=0 OR m.value_minor>0)) OR (m.kind='return' AND (m.quantity_milli<=0 OR m.value_minor<0))
      FROM (SELECT f.package_id,m.* FROM pos_stock_moves m JOIN (SELECT DISTINCT s.package_id,f.company_id,f.id,f.version,f.state,f.kind,f.cost_minor,f.quantity_milli,f.currency,f.accounts_json FROM (SELECT 'pos-hotel-charge'::text package_id,s.* FROM pos_sales s WHERE EXISTS(
    SELECT 1 FROM (SELECT p.company_id,s.property_id,s.source_key FROM pms_sources s JOIN pms_properties p ON p.id=s.property_id WHERE s.source_key LIKE 'pos:%') source JOIN (SELECT id,company_id,branch_id,config_json FROM pms_properties) p ON p.id=source.property_id AND p.company_id=source.company_id
    WHERE source.company_id=s.company_id AND p.branch_id=s.branch_id AND source.source_key='pos:'||s.id||':'||s.id)
    OR EXISTS(SELECT 1 FROM pos_room_charge_reversal_requests request WHERE request.company_id=s.company_id AND request.sale_id=s.id)) s JOIN pos_lines l ON l.sale_id=s.id JOIN pos_fulfillments f ON f.id=l.fulfillment_id AND f.company_id=s.company_id) f ON f.id=m.fulfillment_id AND f.company_id=m.company_id) m LEFT JOIN commerce_stock s ON s.warehouse_id=m.warehouse_id AND s.product_id=m.product_id LEFT JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=m.warehouse_id AND w.company_id=m.company_id LEFT JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=m.product_id AND p.company_id=m.company_id,scope WHERE m.company_id=scope.company_id AND m.package_id=scope.package_id
    UNION ALL SELECT 'consumption',f.id,f.version,f.cost_minor,true FROM (SELECT DISTINCT s.package_id,f.company_id,f.id,f.version,f.state,f.kind,f.cost_minor,f.quantity_milli,f.currency,f.accounts_json FROM (SELECT 'pos-hotel-charge'::text package_id,s.* FROM pos_sales s WHERE EXISTS(
    SELECT 1 FROM (SELECT p.company_id,s.property_id,s.source_key FROM pms_sources s JOIN pms_properties p ON p.id=s.property_id WHERE s.source_key LIKE 'pos:%') source JOIN (SELECT id,company_id,branch_id,config_json FROM pms_properties) p ON p.id=source.property_id AND p.company_id=source.company_id
    WHERE source.company_id=s.company_id AND p.branch_id=s.branch_id AND source.source_key='pos:'||s.id||':'||s.id)
    OR EXISTS(SELECT 1 FROM pos_room_charge_reversal_requests request WHERE request.company_id=s.company_id AND request.sale_id=s.id)) s JOIN pos_lines l ON l.sale_id=s.id JOIN pos_fulfillments f ON f.id=l.fulfillment_id AND f.company_id=s.company_id) f,scope WHERE f.company_id=scope.company_id AND f.package_id=scope.package_id AND (
      f.kind='stock' AND f.state='delivered' OR f.kind='recipe' AND f.state IN ('preparing','ready','delivered'))
      AND NOT EXISTS(SELECT 1 FROM (SELECT f.package_id,m.* FROM pos_stock_moves m JOIN (SELECT DISTINCT s.package_id,f.company_id,f.id,f.version,f.state,f.kind,f.cost_minor,f.quantity_milli,f.currency,f.accounts_json FROM (SELECT 'pos-hotel-charge'::text package_id,s.* FROM pos_sales s WHERE EXISTS(
    SELECT 1 FROM (SELECT p.company_id,s.property_id,s.source_key FROM pms_sources s JOIN pms_properties p ON p.id=s.property_id WHERE s.source_key LIKE 'pos:%') source JOIN (SELECT id,company_id,branch_id,config_json FROM pms_properties) p ON p.id=source.property_id AND p.company_id=source.company_id
    WHERE source.company_id=s.company_id AND p.branch_id=s.branch_id AND source.source_key='pos:'||s.id||':'||s.id)
    OR EXISTS(SELECT 1 FROM pos_room_charge_reversal_requests request WHERE request.company_id=s.company_id AND request.sale_id=s.id)) s JOIN pos_lines l ON l.sale_id=s.id JOIN pos_fulfillments f ON f.id=l.fulfillment_id AND f.company_id=s.company_id) f ON f.id=m.fulfillment_id AND f.company_id=m.company_id) m WHERE m.company_id=f.company_id AND m.package_id=f.package_id AND m.fulfillment_id=f.id AND m.kind IN ('sale','kitchen'))
    ORDER BY kind,id"#;
const READ_HOSPITALITY_ADDON_POS_HOTEL: NativeStatement = NativeStatement {
    kind: RD_HOSPITALITY_ADDON_POS_HOTEL,
    sql: SQL_READ_HOSPITALITY_ADDON_POS_HOTEL,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the hospitality addon obligation read `inventory_rd_hospitality_addon_pms_minibar`.
pub const RD_HOSPITALITY_ADDON_PMS_MINIBAR: &str = "inventory_rd_hospitality_addon_pms_minibar";
const SQL_READ_HOSPITALITY_ADDON_PMS_MINIBAR: &str = r#"SELECT 'movement' kind,m.id,m.version,COALESCE(m.value_minor,0) amount,
      m.actual_warehouse_id IS NULL OR m.warehouse_id IS DISTINCT FROM m.actual_warehouse_id OR m.product_id IS DISTINCT FROM m.actual_product_id OR m.quantity_milli IS DISTINCT FROM m.expected_quantity OR m.value_minor>0 OR s.warehouse_id IS NULL OR w.id IS NULL OR p.id IS NULL OR s.quantity_milli<0 OR s.value_minor<0 pending
    FROM (WITH RECURSIVE records AS MATERIALIZED (SELECT p.company_id,r.id,r.property_id,r.kind,r.version,r.updated_at,r.data_json::jsonb data FROM pms_records r JOIN pms_properties p ON p.id=r.property_id),
  origins AS MATERIALIZED (SELECT 'pms-minibar-linen'::text package_id,m.company_id,m.property_id,'minibar:'||m.id source_key,s.record_id entry_id,NULL::bigint expected_total FROM records m LEFT JOIN pms_sources s ON s.property_id=m.property_id AND s.source_key='minibar:'||m.id
      WHERE m.kind='movement' AND m.data->>'kind'='minibar.charge'),
  entries(package_id,company_id,property_id,id) AS (
    SELECT o.package_id,o.company_id,e.property_id,e.id FROM origins o JOIN records e ON e.property_id=o.property_id AND e.id=o.entry_id AND e.kind='entry'
    UNION SELECT e.package_id,e.company_id,r.property_id,r.id FROM entries e JOIN records r ON r.property_id=e.property_id AND r.kind='entry' AND r.data->>'originalId'=e.id),
  account_entries AS MATERIALIZED (SELECT e.package_id,e.company_id,r.property_id,r.data->>'guestAccountId' id,
      r.data->>'kind' IN ('charge','transfer') AND (r.data->>'total')::bigint>0 track_due
    FROM entries e JOIN records r ON r.id=e.id AND r.property_id=e.property_id WHERE
      r.data->>'kind'='adjustment' AND (r.data->>'total')::bigint<0
      OR r.data->>'kind' IN ('charge','transfer') AND (r.data->>'total')::bigint>0 AND NOT EXISTS(
        SELECT 1 FROM entries child JOIN records changed ON changed.id=child.id AND changed.property_id=child.property_id
        WHERE child.package_id=e.package_id AND child.company_id=e.company_id AND changed.data->>'originalId'=e.id AND (changed.data->>'total')::bigint<0)),
  accounts AS MATERIALIZED (SELECT package_id,company_id,property_id,id,bool_or(track_due) track_due FROM account_entries GROUP BY package_id,company_id,property_id,id),
  financial_entries AS MATERIALIZED (SELECT * FROM entries UNION SELECT a.package_id,a.company_id,r.property_id,r.id FROM accounts a JOIN records r ON r.property_id=a.property_id AND r.kind='entry' AND r.data->>'guestAccountId'=a.id),
  movements AS MATERIALIZED (SELECT 'pms-minibar-linen'::text package_id,r.company_id,r.property_id,r.id,r.version,r.updated_at,r.data,i.id item_id,
      i.data->>'warehouseId' warehouse_id,i.data->>'productId' product_id
    FROM records r LEFT JOIN records i ON i.id=r.data->>'itemId' AND i.property_id=r.property_id AND i.kind='item'
    WHERE r.kind='movement' AND r.data->>'kind' IN ('minibar.charge','linen.receive','linen.issue','linen.return','linen.wash','linen.clean','linen.loss')),
  cutover AS MATERIALIZED (SELECT (SELECT (extract(epoch FROM applied_at)*1000)::bigint FROM erpx_migrations WHERE name='1146_pms_linen_pools.sql') cutover_ms),
  pools AS MATERIALIZED (SELECT item_id,property_id,fresh_units,deducted_units,legacy_deducted_units FROM pms_linen_pools),
  itemstate AS MATERIALIZED (SELECT i.id item_id,i.property_id,(i.data->>'clean')::bigint clean_now,(i.data->>'issued')::bigint issued_now,(i.data->>'laundry')::bigint laundry_now,p.fresh_units pool_fresh,p.deducted_units pool_deducted,p.legacy_deducted_units pool_legacy,c.cutover_ms FROM records i LEFT JOIN pools p ON p.item_id=i.id AND p.property_id=i.property_id CROSS JOIN cutover c WHERE i.kind='item' AND i.data->>'kind'='linen'),
  opening AS MATERIALIZED (SELECT st.item_id,st.property_id,st.pool_fresh,st.pool_deducted,st.pool_legacy,st.cutover_ms,st.clean_now-COALESCE(sum(CASE WHEN m.data->>'kind'='linen.receive' THEN (m.data->>'quantity')::bigint WHEN m.data->>'kind'='linen.issue' THEN -(m.data->>'quantity')::bigint WHEN m.data->>'kind'='linen.clean' THEN (m.data->>'quantity')::bigint ELSE 0 END),0) clean_open,st.issued_now-COALESCE(sum(CASE WHEN m.data->>'kind'='linen.issue' THEN (m.data->>'quantity')::bigint WHEN m.data->>'kind' IN ('linen.return','linen.wash','linen.loss') THEN -(m.data->>'quantity')::bigint ELSE 0 END),0) issued_open,st.laundry_now-COALESCE(sum(CASE WHEN m.data->>'kind' IN ('linen.return','linen.wash') THEN (m.data->>'quantity')::bigint WHEN m.data->>'kind'='linen.clean' THEN -(m.data->>'quantity')::bigint ELSE 0 END),0) laundry_open FROM itemstate st LEFT JOIN movements m ON m.item_id=st.item_id AND m.property_id=st.property_id AND st.cutover_ms IS NOT NULL AND m.updated_at>=st.cutover_ms AND m.data->>'kind' LIKE 'linen.%' GROUP BY st.item_id,st.property_id,st.clean_now,st.issued_now,st.laundry_now,st.pool_fresh,st.pool_deducted,st.pool_legacy,st.cutover_ms),
  ordered AS MATERIALIZED (SELECT m.id,m.item_id,m.property_id,m.data->>'kind' kind,(m.data->>'quantity')::bigint q,row_number() OVER (PARTITION BY m.item_id,m.property_id ORDER BY m.updated_at,m.id) rn,count(*) OVER (PARTITION BY m.item_id,m.property_id) cnt FROM movements m JOIN opening op ON op.item_id=m.item_id AND op.property_id=m.property_id WHERE op.cutover_ms IS NOT NULL AND m.updated_at>=op.cutover_ms AND m.data->>'kind' LIKE 'linen.%'),
  walk(item_id,property_id,rn,cnt,id,kind,q,d,clean_after,fresh_after) AS (SELECT o.item_id,o.property_id,o.rn,o.cnt,o.id,o.kind,o.q,CASE WHEN o.kind='linen.issue' THEN GREATEST(0,o.q-op.clean_open) ELSE 0 END,op.clean_open+CASE o.kind WHEN 'linen.receive' THEN o.q WHEN 'linen.issue' THEN -o.q WHEN 'linen.clean' THEN o.q ELSE 0 END,(CASE WHEN o.kind='linen.receive' THEN o.q ELSE 0 END)-CASE WHEN o.kind='linen.issue' THEN GREATEST(0,o.q-op.clean_open) ELSE 0 END FROM ordered o JOIN opening op ON op.item_id=o.item_id AND op.property_id=o.property_id WHERE o.rn=1 UNION ALL SELECT o.item_id,o.property_id,o.rn,o.cnt,o.id,o.kind,o.q,CASE WHEN o.kind='linen.issue' THEN GREATEST(0,o.q-(w.clean_after-w.fresh_after)) ELSE 0 END,w.clean_after+CASE o.kind WHEN 'linen.receive' THEN o.q WHEN 'linen.issue' THEN -o.q WHEN 'linen.clean' THEN o.q ELSE 0 END,w.fresh_after+(CASE WHEN o.kind='linen.receive' THEN o.q ELSE 0 END)-CASE WHEN o.kind='linen.issue' THEN GREATEST(0,o.q-(w.clean_after-w.fresh_after)) ELSE 0 END FROM walk w JOIN ordered o ON o.item_id=w.item_id AND o.property_id=w.property_id AND o.rn=w.rn+1),
  finalstate AS MATERIALIZED (SELECT w.item_id,w.property_id,w.fresh_after fresh_final,op.pool_legacy+(SELECT sum(w2.d) FROM walk w2 WHERE w2.item_id=w.item_id AND w2.property_id=w.property_id) deducted_final FROM walk w JOIN opening op ON op.item_id=w.item_id AND op.property_id=w.property_id WHERE w.rn=w.cnt)
  SELECT m.package_id,m.company_id,m.property_id,m.id,m.version,m.warehouse_id,m.product_id,CASE WHEN m.data->>'kind'='minibar.charge' THEN -(m.data->>'quantity')::bigint*1000 WHEN m.data->>'kind'='linen.receive' THEN CASE WHEN c.cutover_ms IS NOT NULL AND m.updated_at>=c.cutover_ms THEN 0 ELSE -(m.data->>'quantity')::bigint*1000 END WHEN m.data->>'kind'='linen.issue' THEN CASE WHEN c.cutover_ms IS NOT NULL AND m.updated_at>=c.cutover_ms AND op.pool_fresh IS NOT NULL AND op.clean_open>=0 AND op.issued_open>=0 AND op.laundry_open>=0 AND op.clean_open+op.issued_open+op.laundry_open=op.pool_legacy AND fs.fresh_final=op.pool_fresh AND fs.deducted_final=op.pool_deducted THEN -w.d*1000 ELSE NULL END WHEN m.data->>'kind' IN ('linen.return','linen.wash','linen.clean','linen.loss') THEN 0 ELSE NULL END expected_quantity,m.data->>'kind' kind,
    s.warehouse_id actual_warehouse_id,s.product_id actual_product_id,s.quantity_milli,s.value_minor FROM movements m LEFT JOIN pms_stock_moves s ON s.id=m.id AND s.property_id=m.property_id LEFT JOIN opening op ON op.item_id=m.item_id AND op.property_id=m.property_id LEFT JOIN walk w ON w.id=m.id AND w.property_id=m.property_id LEFT JOIN finalstate fs ON fs.item_id=m.item_id AND fs.property_id=m.property_id CROSS JOIN cutover c
    WHERE m.data->>'kind'='minibar.charge' OR (m.data->>'kind'='linen.receive' AND s.id IS NOT NULL) OR (m.data->>'kind'='linen.issue' AND (s.id IS NOT NULL OR (c.cutover_ms IS NOT NULL AND m.updated_at>=c.cutover_ms AND ((w.d>0) OR (op.item_id IS NULL OR op.pool_fresh IS NULL OR op.clean_open IS NULL OR op.clean_open<0 OR op.issued_open<0 OR op.laundry_open<0 OR op.clean_open+op.issued_open+op.laundry_open IS DISTINCT FROM op.pool_legacy OR fs.item_id IS NULL OR fs.fresh_final IS DISTINCT FROM op.pool_fresh OR fs.deducted_final IS DISTINCT FROM op.pool_deducted))))) OR (m.data->>'kind' IN ('linen.return','linen.wash','linen.clean','linen.loss') AND s.id IS NOT NULL)) m LEFT JOIN commerce_stock s ON s.warehouse_id=m.warehouse_id AND s.product_id=m.product_id LEFT JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=m.warehouse_id AND w.company_id=m.company_id LEFT JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=m.product_id AND p.company_id=m.company_id WHERE m.company_id=? AND m.package_id=? ORDER BY kind,id"#;
const READ_HOSPITALITY_ADDON_PMS_MINIBAR: NativeStatement = NativeStatement {
    kind: RD_HOSPITALITY_ADDON_PMS_MINIBAR,
    sql: SQL_READ_HOSPITALITY_ADDON_PMS_MINIBAR,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the POS package obligation read `inventory_rd_pos_package_reservations`.
pub const RD_POS_PACKAGE_RESERVATIONS: &str = "inventory_rd_pos_package_reservations";
const SQL_READ_POS_PACKAGE_RESERVATIONS: &str = r#"SELECT r.fulfillment_id,r.warehouse_id,r.product_id,r.version,r.quantity_milli,
      s.quantity_milli available,s.version stock_version FROM (SELECT r.fulfillment_id,r.warehouse_id,r.product_id,r.quantity_milli,f.company_id,f.version FROM pos_reservations r JOIN pos_fulfillments f ON f.id=r.fulfillment_id) r
      LEFT JOIN commerce_stock s ON s.warehouse_id=r.warehouse_id AND s.product_id=r.product_id
      WHERE r.company_id=? ORDER BY r.fulfillment_id,r.warehouse_id,r.product_id"#;
const READ_POS_PACKAGE_RESERVATIONS: NativeStatement = NativeStatement {
    kind: RD_POS_PACKAGE_RESERVATIONS,
    sql: SQL_READ_POS_PACKAGE_RESERVATIONS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the POS package obligation read `inventory_rd_pos_package_facts`.
pub const RD_POS_PACKAGE_FACTS: &str = "inventory_rd_pos_package_facts";
const SQL_READ_POS_PACKAGE_FACTS: &str = r#"WITH scope AS (SELECT ?::text company_id)
    SELECT 'count' kind,c.id,c.version,c.status,c.net_value_minor amount,true pending FROM inventory_counts c,scope WHERE c.company_id=scope.company_id AND c.status NOT IN ('posted','cancelled','rejected') AND NOT EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_posInitialPhysicalStockCount') UNION ALL SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_serviceInitialPhysicalStockCount')) marker WHERE marker.id=c.id)
    UNION ALL SELECT 'transfer',t.id,t.version,t.status,t.total_value_minor,true FROM inventory_transfers t,scope WHERE t.company_id=scope.company_id AND t.status NOT IN ('posted','cancelled','rejected')
    UNION ALL SELECT 'transit',t.id,t.version,t.status,0,true FROM inventory_transit t,scope WHERE t.company_id=scope.company_id AND t.status NOT IN ('completed','cancelled')
    UNION ALL SELECT 'valuation',l.id,l.version,l.status,l.amount_minor,true FROM inventory_landed_costs l,scope WHERE l.company_id=scope.company_id AND l.status NOT IN ('posted','cancelled','rejected')

    UNION ALL SELECT 'pos-initial-count',c.id,c.version,c.status,c.net_value_minor,
      NOT COALESCE(EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_posInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupCommandId' AND goods.record_id=c.company_id AND goods.operation='commerce.pos-posting-setup.initialize' AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupRequestHash'
 JOIN pos_receipts bootstrap ON bootstrap.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapReceiptId' AND bootstrap.company_id=c.company_id AND bootstrap.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapRequestHash'
 JOIN pos_audit bootstrap_audit ON bootstrap_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapAuditId' AND bootstrap_audit.company_id=c.company_id AND bootstrap_audit.record_id=c.company_id AND bootstrap_audit.operation='settings.bootstrap' AND bootstrap_audit.branch_id IS NULL AND bootstrap_audit.details_json::jsonb->'result'=bootstrap.result_json::jsonb AND bootstrap.result_json::jsonb->>'id'=c.company_id AND bootstrap.result_json::jsonb->>'warehouseId'=c.warehouse_id
 JOIN pos_receipts approval ON approval.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalReceiptId' AND approval.company_id=c.company_id AND approval.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalRequestHash'
 JOIN pos_audit approval_audit ON approval_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalAuditId' AND approval_audit.company_id=c.company_id AND approval_audit.record_id=c.company_id AND approval_audit.operation='accounting.approve' AND approval_audit.branch_id IS NULL AND approval_audit.actor_id<>bootstrap_audit.actor_id AND approval_audit.details_json::jsonb->'result'=approval.result_json::jsonb AND approval.result_json::jsonb->>'id'=c.company_id AND approval.result_json::jsonb->>'state'='approved'
 WHERE to_regclass('inventory_pos_initial_physical_sources') IS NOT NULL AND jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount')
 AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'kind'='pos-initial-physical-stock-count' AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'companyId'=c.company_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1' AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source WHERE source.id=c.id AND source.company_id=c.company_id) AND EXISTS(SELECT 1 FROM (WITH terminals AS(
 SELECT 'count'::text kind,count.id,count.company_id,count.status,count.version,
 event.reviewed_version+1 terminal_version,command.command_id
 FROM inventory_counts count JOIN inventory_count_decisions event ON event.count_id=count.id
 JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=count.id AND command.actor_id=event.actor_id
 AND command.operation='inventory.count.'||event.action AND command.authority_json::jsonb->>'companyId'=count.company_id
 AND command.result_json::jsonb->>'status'=count.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text
 WHERE count.status IN ('posted','cancelled','rejected') AND event.action=CASE count.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END
 UNION ALL SELECT 'landed-cost',cost.id,cost.company_id,cost.status,cost.version,event.reviewed_version+1,command.command_id
 FROM inventory_landed_costs cost JOIN inventory_landed_cost_events event ON event.landed_cost_id=cost.id
 JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=cost.id AND command.actor_id=event.actor_id
 AND command.operation='inventory.landed_cost.'||event.action AND command.authority_json::jsonb->>'companyId'=cost.company_id
 AND command.result_json::jsonb->>'status'=cost.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text
 WHERE cost.status IN ('posted','cancelled','rejected') AND event.action=CASE cost.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END
 ) SELECT terminal.* FROM terminals terminal WHERE terminal.terminal_version<=terminal.version AND EXISTS(
 WITH RECURSIVE versions(version) AS(SELECT terminal.terminal_version UNION
 SELECT binding.next_version FROM versions JOIN (SELECT source.company_id,source.target_type,source.target_id,
 source.expected_target_version previous_version,source.expected_target_version+1 next_version,
 command.command_id,to_jsonb(event) event_image,to_jsonb(source) set_image
 FROM attachment_sets source JOIN attachment_events event ON event.company_id=source.company_id AND event.set_id=source.id AND event.action='set.bound'
 JOIN command_receipts command ON command.command_id=source.bound_command_id AND command.record_id=source.target_id AND command.actor_id=event.actor_id
 AND command.authority_json::jsonb->>'companyId'=source.company_id
 WHERE source.state='bound' AND event.details_json::jsonb->>'bindingId'=source.target_id AND
 ((command.operation='attachment.record.bind' AND source.component_kind='record' AND event.details_json::jsonb->>'bindingType'='record_document'
 AND command.result_json::jsonb->>'setId'=source.id AND command.result_json::jsonb->>'version'=(source.expected_target_version+1)::text)
 OR(command.operation='attachment.compatibility.bind' AND event.details_json::jsonb->>'bindingType'='legacy_upload_adapter'
 AND command.result_json::jsonb->>'attachmentSetId'=source.id AND command.result_json::jsonb->>'ownerVersion'=(source.expected_target_version+1)::text))) binding ON binding.previous_version=versions.version
 AND binding.company_id=terminal.company_id AND binding.target_id=terminal.id
 AND (terminal.kind='count' AND binding.target_type IN ('stock_count','inventory_stock_count') OR terminal.kind='landed-cost' AND binding.target_type='landed_cost')
 WHERE binding.next_version<=terminal.version) SELECT 1 FROM versions WHERE version=terminal.version)) terminal WHERE terminal.kind='count' AND terminal.id=c.id AND terminal.company_id=c.company_id AND terminal.status=c.status AND terminal.version=c.version),false)
      FROM inventory_counts c,scope WHERE c.company_id=scope.company_id AND EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_posInitialPhysicalStockCount')) marker WHERE marker.id=c.id)
    UNION ALL SELECT 'pos-initial-stock',concat(stock.warehouse_id,':',stock.product_id),stock.version,'stock',stock.value_minor,stock.quantity_milli<0 OR stock.value_minor<0 FROM commerce_stock stock,scope WHERE EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_posInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupCommandId' AND goods.record_id=c.company_id AND goods.operation='commerce.pos-posting-setup.initialize' AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupRequestHash'
 JOIN pos_receipts bootstrap ON bootstrap.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapReceiptId' AND bootstrap.company_id=c.company_id AND bootstrap.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapRequestHash'
 JOIN pos_audit bootstrap_audit ON bootstrap_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapAuditId' AND bootstrap_audit.company_id=c.company_id AND bootstrap_audit.record_id=c.company_id AND bootstrap_audit.operation='settings.bootstrap' AND bootstrap_audit.branch_id IS NULL AND bootstrap_audit.details_json::jsonb->'result'=bootstrap.result_json::jsonb AND bootstrap.result_json::jsonb->>'id'=c.company_id AND bootstrap.result_json::jsonb->>'warehouseId'=c.warehouse_id
 JOIN pos_receipts approval ON approval.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalReceiptId' AND approval.company_id=c.company_id AND approval.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalRequestHash'
 JOIN pos_audit approval_audit ON approval_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalAuditId' AND approval_audit.company_id=c.company_id AND approval_audit.record_id=c.company_id AND approval_audit.operation='accounting.approve' AND approval_audit.branch_id IS NULL AND approval_audit.actor_id<>bootstrap_audit.actor_id AND approval_audit.details_json::jsonb->'result'=approval.result_json::jsonb AND approval.result_json::jsonb->>'id'=c.company_id AND approval.result_json::jsonb->>'state'='approved'
 WHERE to_regclass('inventory_pos_initial_physical_sources') IS NOT NULL AND jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount')
 AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'kind'='pos-initial-physical-stock-count' AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'companyId'=c.company_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1' AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source JOIN inventory_counts posted ON posted.id=source.id AND posted.company_id=source.company_id AND posted.status='posted' WHERE source.company_id=scope.company_id AND source.warehouse_id=stock.warehouse_id AND source.product_id=stock.product_id)
    ORDER BY kind,id"#;
const READ_POS_PACKAGE_FACTS: NativeStatement = NativeStatement {
    kind: RD_POS_PACKAGE_FACTS,
    sql: SQL_READ_POS_PACKAGE_FACTS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the landed-cost attachment file scope read.
pub const RD_LANDED_ATTACHMENT_FILE_SCOPE: &str = "inventory_rd_landed_attachment_file_scope";
const SQL_RD_LANDED_ATTACHMENT_FILE_SCOPE: &str = r#"SELECT 1 FROM (SELECT s.*,NULL::text department_id FROM (SELECT c.id,c.company_id,c.branch_id,receipt.warehouse_id,c.fulfillment_id,receipt.order_id,receipt.warehouse_active,
 jsonb_build_object('cost',to_jsonb(c)-'version'-'updated_at'-'status'-'approved_by'-'review_reason'-'journal_id','receipt',receipt.witness,'lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM inventory_landed_cost_lines line WHERE line.landed_cost_id=c.id),'[]'::jsonb),'lots',COALESCE((SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id) FROM inventory_landed_cost_lots lot JOIN inventory_landed_cost_lines line ON line.id=lot.landed_cost_line_id WHERE line.landed_cost_id=c.id),'[]'::jsonb)) witness
 FROM inventory_landed_costs c JOIN (SELECT f.id,o.id order_id,o.company_id,o.branch_id,o.warehouse_id,f.journal_id,w.status='active' warehouse_active,
 jsonb_build_object('receipt',jsonb_build_array(f.id,f.order_id,f.fulfillment_date,f.journal_id,f.created_at),'order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.kind,o.currency),'lines',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',fl.id,'orderLine',fl.order_line_id,'product',ol.product_id,'kind',ol.item_type,'quantity',fl.quantity_milli,'value',fl.value_minor,'lots',COALESCE((SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM inventory_fulfillment_lot_allocations a WHERE a.fulfillment_line_id=fl.id),'[]'::jsonb)) ORDER BY fl.id) FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id WHERE fl.fulfillment_id=f.id),'[]'::jsonb)) witness
 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id AND o.kind='purchase' JOIN commerce_warehouses w ON w.id=o.warehouse_id AND w.company_id=o.company_id AND w.branch_id=o.branch_id
 WHERE EXISTS(SELECT 1 FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.item_type<>'service' WHERE fl.fulfillment_id=f.id)) receipt ON receipt.id=c.fulfillment_id AND receipt.company_id=c.company_id AND receipt.branch_id=c.branch_id) s) landed_file_scope WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=landed_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=landed_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=landed_file_scope.department_id))"#;
const READ_LANDED_ATTACHMENT_FILE_SCOPE: NativeStatement = NativeStatement {
    kind: RD_LANDED_ATTACHMENT_FILE_SCOPE,
    sql: SQL_RD_LANDED_ATTACHMENT_FILE_SCOPE,
    bind_count: 8,
    scope: "holding",
};
/// Native successor of the supply package obligation read `inventory_rd_supply_package_obligations`.
pub const RD_SUPPLY_PACKAGE_OBLIGATIONS: &str = "inventory_rd_supply_package_obligations";
const SQL_RD_SUPPLY_PACKAGE_OBLIGATIONS: &str = r#"WITH scope AS(SELECT ?::text company_id,?::boolean full,?::boolean quality_addon,?::boolean advanced_addon),counts AS MATERIALIZED(
 SELECT count.* FROM inventory_counts count,scope WHERE count.company_id=scope.company_id AND NOT EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_initialPhysicalStockCount') UNION ALL SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_manufacturingInitialPhysicalStockCount') UNION ALL SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_posInitialPhysicalStockCount') UNION ALL SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_serviceInitialPhysicalStockCount')) initial_marker WHERE initial_marker.id=count.id) AND (scope.full OR scope.quality_addon AND EXISTS(SELECT 1 FROM (WITH RECURSIVE lineage AS (
 SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds
 UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
 JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
 JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
 WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)
 SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,
 COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,
 CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,
 jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness
 FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id
 LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) quality_source WHERE quality_source.id=count.quality_hold_id AND quality_source.company_id=count.company_id AND quality_source.kind='advanced')) AND NOT EXISTS(
 SELECT 1 FROM (WITH RECURSIVE lineage AS (
 SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds
 UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
 JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
 JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
 WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)
 SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,
 COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,
 CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,
 jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness
 FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id
 LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) source WHERE source.id=count.quality_hold_id AND source.company_id=count.company_id AND source.kind='customer-return'))
 SELECT 'count' kind,c.id,jsonb_build_array(to_jsonb(c),
 (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM inventory_count_lines line WHERE line.count_id=c.id),
 (SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id) FROM inventory_count_lot_lines lot JOIN inventory_count_lines line ON line.id=lot.count_line_id WHERE line.count_id=c.id),
 (SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM inventory_count_decisions event WHERE event.count_id=c.id),
 (SELECT jsonb_agg(to_jsonb(move) ORDER BY move.id) FROM inventory_adjustment_moves move WHERE move.count_id=c.id)) fact,
 NOT COALESCE(EXISTS(SELECT 1 FROM (WITH terminals AS(
 SELECT 'count'::text kind,count.id,count.company_id,count.status,count.version,
 event.reviewed_version+1 terminal_version,command.command_id
 FROM inventory_counts count JOIN inventory_count_decisions event ON event.count_id=count.id
 JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=count.id AND command.actor_id=event.actor_id
 AND command.operation='inventory.count.'||event.action AND command.authority_json::jsonb->>'companyId'=count.company_id
 AND command.result_json::jsonb->>'status'=count.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text
 WHERE count.status IN ('posted','cancelled','rejected') AND event.action=CASE count.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END
 UNION ALL SELECT 'landed-cost',cost.id,cost.company_id,cost.status,cost.version,event.reviewed_version+1,command.command_id
 FROM inventory_landed_costs cost JOIN inventory_landed_cost_events event ON event.landed_cost_id=cost.id
 JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=cost.id AND command.actor_id=event.actor_id
 AND command.operation='inventory.landed_cost.'||event.action AND command.authority_json::jsonb->>'companyId'=cost.company_id
 AND command.result_json::jsonb->>'status'=cost.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text
 WHERE cost.status IN ('posted','cancelled','rejected') AND event.action=CASE cost.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END
 ) SELECT terminal.* FROM terminals terminal WHERE terminal.terminal_version<=terminal.version AND EXISTS(
 WITH RECURSIVE versions(version) AS(SELECT terminal.terminal_version UNION
 SELECT binding.next_version FROM versions JOIN (SELECT source.company_id,source.target_type,source.target_id,
 source.expected_target_version previous_version,source.expected_target_version+1 next_version,
 command.command_id,to_jsonb(event) event_image,to_jsonb(source) set_image
 FROM attachment_sets source JOIN attachment_events event ON event.company_id=source.company_id AND event.set_id=source.id AND event.action='set.bound'
 JOIN command_receipts command ON command.command_id=source.bound_command_id AND command.record_id=source.target_id AND command.actor_id=event.actor_id
 AND command.authority_json::jsonb->>'companyId'=source.company_id
 WHERE source.state='bound' AND event.details_json::jsonb->>'bindingId'=source.target_id AND
 ((command.operation='attachment.record.bind' AND source.component_kind='record' AND event.details_json::jsonb->>'bindingType'='record_document'
 AND command.result_json::jsonb->>'setId'=source.id AND command.result_json::jsonb->>'version'=(source.expected_target_version+1)::text)
 OR(command.operation='attachment.compatibility.bind' AND event.details_json::jsonb->>'bindingType'='legacy_upload_adapter'
 AND command.result_json::jsonb->>'attachmentSetId'=source.id AND command.result_json::jsonb->>'ownerVersion'=(source.expected_target_version+1)::text))) binding ON binding.previous_version=versions.version
 AND binding.company_id=terminal.company_id AND binding.target_id=terminal.id
 AND (terminal.kind='count' AND binding.target_type IN ('stock_count','inventory_stock_count') OR terminal.kind='landed-cost' AND binding.target_type='landed_cost')
 WHERE binding.next_version<=terminal.version) SELECT 1 FROM versions WHERE version=terminal.version)) terminal WHERE terminal.kind='count' AND terminal.id=c.id AND terminal.company_id=c.company_id AND terminal.status=c.status AND terminal.version=c.version),false) pending
 FROM counts c
 UNION ALL SELECT 'transfer',t.id,jsonb_build_array(to_jsonb(t),
 (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM inventory_transfer_lines line WHERE line.transfer_id=t.id),
 (SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM inventory_transfer_decisions event WHERE event.transfer_id=t.id),
 (SELECT jsonb_agg(to_jsonb(move) ORDER BY move.id) FROM inventory_transfer_moves move WHERE move.transfer_id=t.id)),
 NOT COALESCE(t.status IN ('posted','cancelled','rejected') AND EXISTS(SELECT 1 FROM inventory_transfer_decisions event JOIN command_receipts receipt
 ON receipt.command_id=event.command_id AND receipt.record_id=t.id AND receipt.actor_id=event.actor_id AND receipt.operation='inventory.transfer.'||event.action
 AND receipt.authority_json::jsonb->>'companyId'=t.company_id AND receipt.result_json::jsonb->>'status'=t.status
 WHERE event.transfer_id=t.id AND event.reviewed_version<t.version AND event.action=CASE t.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END)
 AND (t.status<>'posted' OR EXISTS(SELECT 1 FROM inventory_transfer_lines line WHERE line.transfer_id=t.id))
 AND (t.status<>'posted' OR t.delivery_mode<>'transit' OR EXISTS(SELECT 1 FROM inventory_transit transit WHERE transit.transfer_id=t.id AND transit.company_id=t.company_id)),false)
 FROM inventory_transfers t,scope WHERE scope.full AND t.company_id=scope.company_id
 UNION ALL SELECT 'transit',t.id,jsonb_build_array(to_jsonb(t),
 (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM inventory_transit_lines line WHERE line.transit_id=t.id),
 (SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM inventory_transit_events event WHERE event.transit_id=t.id),
 (SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id) FROM inventory_transit_lots lot JOIN inventory_transit_lines line ON line.id=lot.transit_line_id WHERE line.transit_id=t.id)),
 NOT COALESCE((t.status='cancelled' AND EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=t.id AND receipt.operation='inventory.transit.cancel'
 AND receipt.authority_json::jsonb->>'companyId'=t.company_id AND receipt.result_json::jsonb->>'version'=t.version::text)
 AND EXISTS(SELECT 1 FROM inventory_transit_events event WHERE event.transit_id=t.id AND event.kind='cancel'))
 OR(t.status='completed' AND EXISTS(SELECT 1 FROM inventory_transit_lines line WHERE line.transit_id=t.id)
 AND NOT EXISTS(SELECT 1 FROM inventory_transit_lines line WHERE line.transit_id=t.id AND (line.received_milli+line.lost_milli<>line.quantity_milli OR line.settled_value_minor<>line.value_minor
 OR line.received_milli<>COALESCE((SELECT sum(event.quantity_milli) FROM inventory_transit_events event WHERE event.line_id=line.id AND event.kind='receipt'),0)
 OR line.lost_milli<>COALESCE((SELECT sum(event.quantity_milli) FROM inventory_transit_events event WHERE event.line_id=line.id AND event.kind='loss_approved'),0)))
 AND NOT EXISTS(SELECT 1 FROM inventory_transit_events proposal WHERE proposal.transit_id=t.id AND proposal.kind='loss_requested'
 AND NOT EXISTS(SELECT 1 FROM inventory_transit_events decision WHERE decision.proposal_id=proposal.id)))),false)
 FROM inventory_transit t,scope WHERE scope.full AND t.company_id=scope.company_id
 UNION ALL SELECT 'landed-cost',cost.id,jsonb_build_array(to_jsonb(cost),
 (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM inventory_landed_cost_lines line WHERE line.landed_cost_id=cost.id),
 (SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM inventory_landed_cost_events event WHERE event.landed_cost_id=cost.id),
 (SELECT jsonb_agg(to_jsonb(move) ORDER BY move.id) FROM inventory_landed_cost_moves move WHERE move.landed_cost_id=cost.id)),
 NOT COALESCE(EXISTS(SELECT 1 FROM (WITH terminals AS(
 SELECT 'count'::text kind,count.id,count.company_id,count.status,count.version,
 event.reviewed_version+1 terminal_version,command.command_id
 FROM inventory_counts count JOIN inventory_count_decisions event ON event.count_id=count.id
 JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=count.id AND command.actor_id=event.actor_id
 AND command.operation='inventory.count.'||event.action AND command.authority_json::jsonb->>'companyId'=count.company_id
 AND command.result_json::jsonb->>'status'=count.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text
 WHERE count.status IN ('posted','cancelled','rejected') AND event.action=CASE count.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END
 UNION ALL SELECT 'landed-cost',cost.id,cost.company_id,cost.status,cost.version,event.reviewed_version+1,command.command_id
 FROM inventory_landed_costs cost JOIN inventory_landed_cost_events event ON event.landed_cost_id=cost.id
 JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=cost.id AND command.actor_id=event.actor_id
 AND command.operation='inventory.landed_cost.'||event.action AND command.authority_json::jsonb->>'companyId'=cost.company_id
 AND command.result_json::jsonb->>'status'=cost.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text
 WHERE cost.status IN ('posted','cancelled','rejected') AND event.action=CASE cost.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END
 ) SELECT terminal.* FROM terminals terminal WHERE terminal.terminal_version<=terminal.version AND EXISTS(
 WITH RECURSIVE versions(version) AS(SELECT terminal.terminal_version UNION
 SELECT binding.next_version FROM versions JOIN (SELECT source.company_id,source.target_type,source.target_id,
 source.expected_target_version previous_version,source.expected_target_version+1 next_version,
 command.command_id,to_jsonb(event) event_image,to_jsonb(source) set_image
 FROM attachment_sets source JOIN attachment_events event ON event.company_id=source.company_id AND event.set_id=source.id AND event.action='set.bound'
 JOIN command_receipts command ON command.command_id=source.bound_command_id AND command.record_id=source.target_id AND command.actor_id=event.actor_id
 AND command.authority_json::jsonb->>'companyId'=source.company_id
 WHERE source.state='bound' AND event.details_json::jsonb->>'bindingId'=source.target_id AND
 ((command.operation='attachment.record.bind' AND source.component_kind='record' AND event.details_json::jsonb->>'bindingType'='record_document'
 AND command.result_json::jsonb->>'setId'=source.id AND command.result_json::jsonb->>'version'=(source.expected_target_version+1)::text)
 OR(command.operation='attachment.compatibility.bind' AND event.details_json::jsonb->>'bindingType'='legacy_upload_adapter'
 AND command.result_json::jsonb->>'attachmentSetId'=source.id AND command.result_json::jsonb->>'ownerVersion'=(source.expected_target_version+1)::text))) binding ON binding.previous_version=versions.version
 AND binding.company_id=terminal.company_id AND binding.target_id=terminal.id
 AND (terminal.kind='count' AND binding.target_type IN ('stock_count','inventory_stock_count') OR terminal.kind='landed-cost' AND binding.target_type='landed_cost')
 WHERE binding.next_version<=terminal.version) SELECT 1 FROM versions WHERE version=terminal.version)) terminal WHERE terminal.kind='landed-cost' AND terminal.id=cost.id AND terminal.company_id=cost.company_id AND terminal.status=cost.status AND terminal.version=cost.version)
 AND (cost.status<>'posted' OR cost.amount_minor=COALESCE((SELECT sum(move.value_minor) FROM inventory_landed_cost_moves move WHERE move.landed_cost_id=cost.id),0)),false)
 FROM inventory_landed_costs cost,scope WHERE (scope.full OR scope.advanced_addon) AND cost.company_id=scope.company_id
 UNION ALL SELECT 'invalid-stock',concat(stock.warehouse_id,':',stock.product_id),to_jsonb(stock),stock.quantity_milli<0 OR stock.value_minor<0
 FROM commerce_stock stock JOIN commerce_warehouses warehouse ON warehouse.id=stock.warehouse_id CROSS JOIN scope WHERE warehouse.company_id=scope.company_id AND scope.full
 ORDER BY kind,id"#;
const READ_RD_SUPPLY_PACKAGE_OBLIGATIONS: NativeStatement = NativeStatement {
    kind: RD_SUPPLY_PACKAGE_OBLIGATIONS,
    sql: SQL_RD_SUPPLY_PACKAGE_OBLIGATIONS,
    bind_count: 4,
    scope: "holding",
};

/// Native successor of the sales package obligation read (sales selection) `inventory_rd_sales_package_obligations_sales`.
pub const RD_SALES_PACKAGE_OBLIGATIONS_SALES: &str = "inventory_rd_sales_package_obligations_sales";
const SQL_RD_SALES_PACKAGE_OBLIGATIONS_SALES: &str = r#"WITH scope AS(SELECT ?::text company_id),orders AS MATERIALIZED(SELECT o.* FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) o,scope WHERE o.company_id=scope.company_id),deliveries AS MATERIALIZED(SELECT f.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') f,scope WHERE f.company_id=scope.company_id),returns AS MATERIALIZED(SELECT r.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') r,scope WHERE r.company_id=scope.company_id OR r.source_company=scope.company_id),holds AS MATERIALIZED(SELECT h.* FROM (WITH RECURSIVE anchors AS(
 SELECT h.id,h.company_id source_company FROM inventory_quality_holds h WHERE h.source_type='customer_return'
 UNION SELECT origin.hold_id,origin.company_id FROM (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin WHERE origin.kind='customer-return'),
 lineage AS(SELECT anchors.id,anchors.source_company,0 depth FROM anchors UNION ALL
 SELECT child.id,parent.source_company,parent.depth+1 FROM lineage parent JOIN inventory_quality_holds original ON original.id=parent.id
 JOIN inventory_counts count ON count.id=original.disposition_count_id AND count.quality_hold_id=original.id AND count.status='posted'
 JOIN inventory_quality_disposition_events event ON event.hold_id=original.id AND event.count_id=count.id AND event.action='post'
 JOIN inventory_quality_holds child ON child.id=original.id||'-remaining-'||count.id AND child.source_id=original.source_id||':remaining:'||count.id
 WHERE parent.depth<64)
 SELECT DISTINCT ON(h.id,lineage.source_company) h.*,lineage.source_company,lineage.depth source_depth FROM lineage JOIN inventory_quality_holds h ON h.id=lineage.id ORDER BY h.id,lineage.source_company,lineage.depth DESC) h,scope WHERE h.company_id=scope.company_id OR h.source_company=scope.company_id)
 SELECT 'reservation' kind,r.id,to_jsonb(r) fact,r.quantity_milli>r.consumed_milli+r.released_milli OR r.quantity_milli<r.consumed_milli+r.released_milli OR r.warehouse_id<>o.warehouse_id OR r.product_id<>line.product_id pending FROM inventory_order_reservations r JOIN (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) line ON line.id=r.order_line_id JOIN orders o ON o.id=line.order_id
 UNION ALL SELECT 'delivery-stock',concat(f.id,':',line.product_id),jsonb_build_object('delivery',f.id,'product',line.product_id,'quantity',sum(line.quantity_milli),'value',sum(line.value_minor)),COALESCE((SELECT sum(move.quantity_milli) FROM (SELECT * FROM commerce_stock_moves) move WHERE move.fulfillment_id=f.id AND move.product_id=line.product_id AND move.warehouse_id=f.warehouse_id),0)<>-sum(line.quantity_milli) OR COALESCE((SELECT sum(move.value_minor) FROM (SELECT * FROM commerce_stock_moves) move WHERE move.fulfillment_id=f.id AND move.product_id=line.product_id AND move.warehouse_id=f.warehouse_id),0)<>-sum(line.value_minor) FROM deliveries f JOIN (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') line ON line.fulfillment_id=f.id JOIN (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) original ON original.id=line.order_line_id WHERE original.item_type<>'service' GROUP BY f.id,f.warehouse_id,line.product_id
 UNION ALL SELECT 'return-stock',concat(r.id,':',line.product_id),jsonb_build_object('return',r.id,'product',line.product_id,'quantity',sum(line.quantity_milli),'value',sum(line.value_minor)),COALESCE((SELECT sum(move.quantity_milli) FROM (SELECT * FROM commerce_return_stock_moves) move WHERE move.return_id=r.id AND move.product_id=line.product_id AND move.warehouse_id=r.warehouse_id),0)<>sum(line.quantity_milli) OR COALESCE((SELECT sum(move.value_minor) FROM (SELECT * FROM commerce_return_stock_moves) move WHERE move.return_id=r.id AND move.product_id=line.product_id AND move.warehouse_id=r.warehouse_id),0)<>sum(line.value_minor) FROM returns r JOIN (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') line ON line.return_id=r.id JOIN (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') delivered ON delivered.id=line.fulfillment_line_id JOIN (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) original ON original.id=delivered.order_line_id WHERE r.status IN ('approved','posted') AND original.item_type<>'service' GROUP BY r.id,r.warehouse_id,line.product_id
 UNION ALL SELECT 'delivery-lot',allocation.id,to_jsonb(allocation),lot.id IS NULL OR lot.company_id<>f.company_id OR lot.product_id<>original.product_id OR allocation.quantity_milli<=0 OR allocation.value_minor<0 FROM inventory_fulfillment_lot_allocations allocation JOIN (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') line ON line.id=allocation.fulfillment_line_id JOIN deliveries f ON f.id=line.fulfillment_id JOIN (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) original ON original.id=line.order_line_id LEFT JOIN inventory_lots lot ON lot.id=allocation.lot_id
 UNION ALL SELECT 'missing-quality-hold',origin.hold_id,to_jsonb(origin),true FROM (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin CROSS JOIN scope WHERE origin.kind='customer-return' AND origin.company_id=scope.company_id AND NOT EXISTS(SELECT 1 FROM inventory_quality_holds hold WHERE hold.id=origin.hold_id AND hold.company_id=origin.company_id)
 UNION ALL SELECT 'quality-hold',hold.id,to_jsonb(hold),hold.company_id<>hold.source_company OR hold.source_depth>=64 OR NOT COALESCE((hold.status='released' AND EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=hold.id AND receipt.operation='quality.hold.release' AND receipt.actor_id=hold.released_by AND receipt.authority_json::jsonb->>'companyId'=hold.company_id AND receipt.result_json::jsonb->>'version'=hold.version::text)) OR(hold.status='cancelled' AND EXISTS(SELECT 1 FROM (SELECT * FROM inventory_quality_cancellations) event JOIN command_receipts receipt ON event.id='quality-cancel-'||receipt.command_id AND receipt.operation='quality.hold.cancel.approve' AND receipt.record_id=hold.id AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=hold.company_id WHERE event.hold_id=hold.id AND event.action='approve' AND event.version=hold.version)) OR(hold.status='disposed' AND EXISTS(SELECT 1 FROM inventory_counts count JOIN (SELECT * FROM inventory_quality_disposition_events) event ON event.count_id=count.id AND event.hold_id=hold.id AND event.action='post' WHERE count.id=hold.disposition_count_id AND count.quality_hold_id=hold.id AND count.company_id=hold.company_id AND count.warehouse_id=hold.warehouse_id AND count.status='posted')),false) FROM holds hold
 UNION ALL SELECT 'quality-source',hold.id,to_jsonb(origin),NOT COALESCE(origin.id IS NOT NULL AND (origin.kind='customer-return' OR hold.spec_id IS NOT NULL AND EXISTS(SELECT 1 FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') line JOIN returns r ON r.id=line.return_id WHERE line.id=hold.source_id AND r.company_id=hold.company_id AND r.status IN ('approved','posted'))),false) FROM holds hold LEFT JOIN (WITH RECURSIVE lineage AS (
 SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds
 UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
 JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
 JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
 WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)
 SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,
 COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,
 CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,
 jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness
 FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id
 LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) origin ON origin.id=hold.id AND origin.company_id=hold.company_id
 UNION ALL SELECT 'disposal-count',count.id,to_jsonb(count),count.company_id<>hold.company_id OR count.status NOT IN ('posted','cancelled','rejected') OR count.status='posted' AND count.net_value_minor<>0 AND count.journal_id IS NULL OR NOT EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,c.quality_hold_id,source.kind,source.stock_capability,source.finance_capability,source.witness source_witness,receipt.command_id source_command_id
 FROM inventory_counts c JOIN inventory_quality_holds h ON h.id=c.quality_hold_id AND h.company_id=c.company_id AND h.branch_id=c.branch_id AND h.warehouse_id=c.warehouse_id
 JOIN inventory_quality_disposition_events e ON e.hold_id=h.id AND e.count_id=c.id AND e.action='request' AND e.actor_id=c.created_by
 JOIN command_receipts receipt ON receipt.operation='quality.hold.disposition.scrap' AND receipt.record_id=h.id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id AND receipt.result_json::jsonb->>'countId'=c.id AND e.id='quality-disposition-'||receipt.command_id AND c.id='quality-scrap-'||receipt.command_id
 JOIN (WITH RECURSIVE lineage AS (
 SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds
 UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
 JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
 JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
 WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)
 SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,
 COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,
 CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,
 jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness
 FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id
 LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) source ON source.id=h.id AND source.company_id=h.company_id
 WHERE c.created_by=c.prepared_by AND EXISTS(SELECT 1 FROM inventory_count_lines line WHERE line.count_id=c.id AND line.product_id=h.product_id AND line.snapshot_quantity_milli>line.counted_quantity_milli)
 AND NOT EXISTS(SELECT 1 FROM inventory_count_lines line WHERE line.count_id=c.id AND line.product_id<>h.product_id)
 AND (c.status IN ('rejected','cancelled') OR (h.disposition_count_id=c.id AND h.disposition_kind='scrap' AND h.disposition_quantity_milli>0 AND h.last_result='fail' AND h.status IN ('disposition_pending','disposed')))) source WHERE source.id=count.id AND source.company_id=count.company_id) FROM inventory_counts count JOIN holds hold ON hold.id=count.quality_hold_id
 UNION ALL SELECT 'initial-physical-count',count.id,jsonb_build_array(to_jsonb(count),
 (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM inventory_count_lines line WHERE line.count_id=count.id),
 (SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id) FROM inventory_count_lot_lines lot JOIN inventory_count_lines line ON line.id=lot.count_line_id WHERE line.count_id=count.id),
 (SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM inventory_count_decisions event WHERE event.count_id=count.id),
 (SELECT jsonb_agg(to_jsonb(move) ORDER BY move.id) FROM inventory_adjustment_moves move WHERE move.count_id=count.id)),
 NOT COALESCE(EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_initialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupCommandId' AND goods.operation='commerce.sales-goods-posting-setup.initialize' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupRequestHash'
 WHERE jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'kind'='initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source WHERE source.id=count.id AND source.company_id=count.company_id)
 AND EXISTS(SELECT 1 FROM (WITH terminals AS(
 SELECT 'count'::text kind,count.id,count.company_id,count.status,count.version,
 event.reviewed_version+1 terminal_version,command.command_id
 FROM inventory_counts count JOIN inventory_count_decisions event ON event.count_id=count.id
 JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=count.id AND command.actor_id=event.actor_id
 AND command.operation='inventory.count.'||event.action AND command.authority_json::jsonb->>'companyId'=count.company_id
 AND command.result_json::jsonb->>'status'=count.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text
 WHERE count.status IN ('posted','cancelled','rejected') AND event.action=CASE count.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END
 UNION ALL SELECT 'landed-cost',cost.id,cost.company_id,cost.status,cost.version,event.reviewed_version+1,command.command_id
 FROM inventory_landed_costs cost JOIN inventory_landed_cost_events event ON event.landed_cost_id=cost.id
 JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=cost.id AND command.actor_id=event.actor_id
 AND command.operation='inventory.landed_cost.'||event.action AND command.authority_json::jsonb->>'companyId'=cost.company_id
 AND command.result_json::jsonb->>'status'=cost.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text
 WHERE cost.status IN ('posted','cancelled','rejected') AND event.action=CASE cost.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END
 ) SELECT terminal.* FROM terminals terminal WHERE terminal.terminal_version<=terminal.version AND EXISTS(
 WITH RECURSIVE versions(version) AS(SELECT terminal.terminal_version UNION
 SELECT binding.next_version FROM versions JOIN (SELECT source.company_id,source.target_type,source.target_id,
 source.expected_target_version previous_version,source.expected_target_version+1 next_version,
 command.command_id,to_jsonb(event) event_image,to_jsonb(source) set_image
 FROM attachment_sets source JOIN attachment_events event ON event.company_id=source.company_id AND event.set_id=source.id AND event.action='set.bound'
 JOIN command_receipts command ON command.command_id=source.bound_command_id AND command.record_id=source.target_id AND command.actor_id=event.actor_id
 AND command.authority_json::jsonb->>'companyId'=source.company_id
 WHERE source.state='bound' AND event.details_json::jsonb->>'bindingId'=source.target_id AND
 ((command.operation='attachment.record.bind' AND source.component_kind='record' AND event.details_json::jsonb->>'bindingType'='record_document'
 AND command.result_json::jsonb->>'setId'=source.id AND command.result_json::jsonb->>'version'=(source.expected_target_version+1)::text)
 OR(command.operation='attachment.compatibility.bind' AND event.details_json::jsonb->>'bindingType'='legacy_upload_adapter'
 AND command.result_json::jsonb->>'attachmentSetId'=source.id AND command.result_json::jsonb->>'ownerVersion'=(source.expected_target_version+1)::text))) binding ON binding.previous_version=versions.version
 AND binding.company_id=terminal.company_id AND binding.target_id=terminal.id
 AND (terminal.kind='count' AND binding.target_type IN ('stock_count','inventory_stock_count') OR terminal.kind='landed-cost' AND binding.target_type='landed_cost')
 WHERE binding.next_version<=terminal.version) SELECT 1 FROM versions WHERE version=terminal.version)) terminal WHERE terminal.kind='count' AND terminal.id=count.id AND terminal.company_id=count.company_id AND terminal.status=count.status AND terminal.version=count.version),false)
 FROM inventory_counts count CROSS JOIN scope WHERE count.company_id=scope.company_id AND TRUE AND EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_initialPhysicalStockCount')) raw_marker WHERE raw_marker.id=count.id)
 UNION ALL SELECT 'initial-physical-stock',concat(stock.warehouse_id,':',stock.product_id),to_jsonb(stock),stock.quantity_milli<0 OR stock.value_minor<0
 FROM (SELECT * FROM commerce_stock) stock CROSS JOIN scope WHERE TRUE AND EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_initialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupCommandId' AND goods.operation='commerce.sales-goods-posting-setup.initialize' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupRequestHash'
 WHERE jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'kind'='initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source JOIN inventory_counts posted_count ON posted_count.id=source.id AND posted_count.company_id=source.company_id AND posted_count.status='posted' WHERE source.company_id=scope.company_id AND source.warehouse_id=stock.warehouse_id AND source.product_id=stock.product_id)
 UNION ALL SELECT 'stock-invalid',concat(stock.warehouse_id,':',stock.product_id),to_jsonb(stock),stock.quantity_milli<0 OR stock.value_minor<0 FROM (SELECT * FROM commerce_stock) stock WHERE EXISTS(SELECT 1 FROM orders o JOIN (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) line ON line.order_id=o.id WHERE o.warehouse_id=stock.warehouse_id AND line.product_id=stock.product_id) ORDER BY kind,id"#;
const READ_RD_SALES_PACKAGE_OBLIGATIONS_SALES: NativeStatement = NativeStatement {
    kind: RD_SALES_PACKAGE_OBLIGATIONS_SALES,
    sql: SQL_RD_SALES_PACKAGE_OBLIGATIONS_SALES,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the sales package obligation read (ecommerce selection) `inventory_rd_sales_package_obligations_ecommerce`.
pub const RD_SALES_PACKAGE_OBLIGATIONS_ECOMMERCE: &str =
    "inventory_rd_sales_package_obligations_ecommerce";
const SQL_RD_SALES_PACKAGE_OBLIGATIONS_ECOMMERCE: &str = r#"WITH scope AS(SELECT ?::text company_id),orders AS MATERIALIZED(SELECT o.* FROM (SELECT native.* FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native WHERE native.id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) o,scope WHERE o.company_id=scope.company_id),deliveries AS MATERIALIZED(SELECT f.* FROM (SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) f,scope WHERE f.company_id=scope.company_id),returns AS MATERIALIZED(SELECT r.* FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) r,scope WHERE r.company_id=scope.company_id OR r.source_company=scope.company_id),holds AS MATERIALIZED(SELECT h.* FROM (SELECT native.* FROM (WITH RECURSIVE anchors AS(
 SELECT h.id,h.company_id source_company FROM inventory_quality_holds h WHERE h.source_type='customer_return'
 UNION SELECT origin.hold_id,origin.company_id FROM (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin WHERE origin.kind='customer-return'),
 lineage AS(SELECT anchors.id,anchors.source_company,0 depth FROM anchors UNION ALL
 SELECT child.id,parent.source_company,parent.depth+1 FROM lineage parent JOIN inventory_quality_holds original ON original.id=parent.id
 JOIN inventory_counts count ON count.id=original.disposition_count_id AND count.quality_hold_id=original.id AND count.status='posted'
 JOIN inventory_quality_disposition_events event ON event.hold_id=original.id AND event.count_id=count.id AND event.action='post'
 JOIN inventory_quality_holds child ON child.id=original.id||'-remaining-'||count.id AND child.source_id=original.source_id||':remaining:'||count.id
 WHERE parent.depth<64)
 SELECT DISTINCT ON(h.id,lineage.source_company) h.*,lineage.source_company,lineage.depth source_depth FROM lineage JOIN inventory_quality_holds h ON h.id=lineage.id ORDER BY h.id,lineage.source_company,lineage.depth DESC) native WHERE native.id IN (WITH RECURSIVE anchors AS(
 SELECT origin.hold_id id FROM (SELECT native.* FROM (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) native WHERE native.kind='customer-return' AND native.owner_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) returned)) origin
 UNION SELECT hold.id FROM inventory_quality_holds hold WHERE hold.source_type='customer_return' AND (hold.source_id IN (SELECT id FROM (SELECT native.* FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)) line) OR hold.source_id IN (SELECT id FROM (SELECT native.* FROM (SELECT allocation.* FROM commerce_return_lot_allocations allocation JOIN commerce_return_lines line ON line.id=allocation.return_line_id JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_line_id IN (SELECT id FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') line WHERE line.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source))) lot))),
 lineage AS(SELECT id,0 depth FROM anchors UNION ALL SELECT child.id,parent.depth+1 FROM lineage parent JOIN inventory_quality_holds original ON original.id=parent.id JOIN inventory_counts count ON count.id=original.disposition_count_id AND count.quality_hold_id=original.id AND count.status='posted' JOIN inventory_quality_disposition_events event ON event.hold_id=original.id AND event.count_id=count.id AND event.action='post' JOIN inventory_quality_holds child ON child.id=original.id||'-remaining-'||count.id AND child.source_id=original.source_id||':remaining:'||count.id WHERE parent.depth<64) SELECT DISTINCT id FROM lineage)) h,scope WHERE h.company_id=scope.company_id OR h.source_company=scope.company_id)
 SELECT 'reservation' kind,r.id,to_jsonb(r) fact,r.quantity_milli>r.consumed_milli+r.released_milli OR r.quantity_milli<r.consumed_milli+r.released_milli OR r.warehouse_id<>o.warehouse_id OR r.product_id<>line.product_id pending FROM inventory_order_reservations r JOIN (SELECT native.* FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) line ON line.id=r.order_line_id JOIN orders o ON o.id=line.order_id
 UNION ALL SELECT 'delivery-stock',concat(f.id,':',line.product_id),jsonb_build_object('delivery',f.id,'product',line.product_id,'quantity',sum(line.quantity_milli),'value',sum(line.value_minor)),COALESCE((SELECT sum(move.quantity_milli) FROM (SELECT * FROM commerce_stock_moves) move WHERE move.fulfillment_id=f.id AND move.product_id=line.product_id AND move.warehouse_id=f.warehouse_id),0)<>-sum(line.quantity_milli) OR COALESCE((SELECT sum(move.value_minor) FROM (SELECT * FROM commerce_stock_moves) move WHERE move.fulfillment_id=f.id AND move.product_id=line.product_id AND move.warehouse_id=f.warehouse_id),0)<>-sum(line.value_minor) FROM deliveries f JOIN (SELECT native.* FROM (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) line ON line.fulfillment_id=f.id JOIN (SELECT native.* FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) original ON original.id=line.order_line_id WHERE original.item_type<>'service' GROUP BY f.id,f.warehouse_id,line.product_id
 UNION ALL SELECT 'return-stock',concat(r.id,':',line.product_id),jsonb_build_object('return',r.id,'product',line.product_id,'quantity',sum(line.quantity_milli),'value',sum(line.value_minor)),COALESCE((SELECT sum(move.quantity_milli) FROM (SELECT * FROM commerce_return_stock_moves) move WHERE move.return_id=r.id AND move.product_id=line.product_id AND move.warehouse_id=r.warehouse_id),0)<>sum(line.quantity_milli) OR COALESCE((SELECT sum(move.value_minor) FROM (SELECT * FROM commerce_return_stock_moves) move WHERE move.return_id=r.id AND move.product_id=line.product_id AND move.warehouse_id=r.warehouse_id),0)<>sum(line.value_minor) FROM returns r JOIN (SELECT native.* FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)) line ON line.return_id=r.id JOIN (SELECT native.* FROM (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) delivered ON delivered.id=line.fulfillment_line_id JOIN (SELECT native.* FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) original ON original.id=delivered.order_line_id WHERE r.status IN ('approved','posted') AND original.item_type<>'service' GROUP BY r.id,r.warehouse_id,line.product_id
 UNION ALL SELECT 'delivery-lot',allocation.id,to_jsonb(allocation),lot.id IS NULL OR lot.company_id<>f.company_id OR lot.product_id<>original.product_id OR allocation.quantity_milli<=0 OR allocation.value_minor<0 FROM inventory_fulfillment_lot_allocations allocation JOIN (SELECT native.* FROM (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) line ON line.id=allocation.fulfillment_line_id JOIN deliveries f ON f.id=line.fulfillment_id JOIN (SELECT native.* FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) original ON original.id=line.order_line_id LEFT JOIN inventory_lots lot ON lot.id=allocation.lot_id
 UNION ALL SELECT 'missing-quality-hold',origin.hold_id,to_jsonb(origin),true FROM (SELECT native.* FROM (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) native WHERE native.kind='customer-return' AND native.owner_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) returned)) origin CROSS JOIN scope WHERE origin.kind='customer-return' AND origin.company_id=scope.company_id AND NOT EXISTS(SELECT 1 FROM inventory_quality_holds hold WHERE hold.id=origin.hold_id AND hold.company_id=origin.company_id)
 UNION ALL SELECT 'quality-hold',hold.id,to_jsonb(hold),hold.company_id<>hold.source_company OR hold.source_depth>=64 OR NOT COALESCE((hold.status='released' AND EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=hold.id AND receipt.operation='quality.hold.release' AND receipt.actor_id=hold.released_by AND receipt.authority_json::jsonb->>'companyId'=hold.company_id AND receipt.result_json::jsonb->>'version'=hold.version::text)) OR(hold.status='cancelled' AND EXISTS(SELECT 1 FROM (SELECT * FROM inventory_quality_cancellations) event JOIN command_receipts receipt ON event.id='quality-cancel-'||receipt.command_id AND receipt.operation='quality.hold.cancel.approve' AND receipt.record_id=hold.id AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=hold.company_id WHERE event.hold_id=hold.id AND event.action='approve' AND event.version=hold.version)) OR(hold.status='disposed' AND EXISTS(SELECT 1 FROM inventory_counts count JOIN (SELECT * FROM inventory_quality_disposition_events) event ON event.count_id=count.id AND event.hold_id=hold.id AND event.action='post' WHERE count.id=hold.disposition_count_id AND count.quality_hold_id=hold.id AND count.company_id=hold.company_id AND count.warehouse_id=hold.warehouse_id AND count.status='posted')),false) FROM holds hold
 UNION ALL SELECT 'quality-source',hold.id,to_jsonb(origin),NOT COALESCE(origin.id IS NOT NULL AND (origin.kind='customer-return' OR hold.spec_id IS NOT NULL AND EXISTS(SELECT 1 FROM (SELECT native.* FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)) line JOIN returns r ON r.id=line.return_id WHERE line.id=hold.source_id AND r.company_id=hold.company_id AND r.status IN ('approved','posted'))),false) FROM holds hold LEFT JOIN (WITH RECURSIVE lineage AS (
 SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds
 UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
 JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
 JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
 WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)
 SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,
 COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,
 CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,
 jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness
 FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id
 LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) origin ON origin.id=hold.id AND origin.company_id=hold.company_id
 UNION ALL SELECT 'disposal-count',count.id,to_jsonb(count),count.company_id<>hold.company_id OR count.status NOT IN ('posted','cancelled','rejected') OR count.status='posted' AND count.net_value_minor<>0 AND count.journal_id IS NULL OR NOT EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,c.quality_hold_id,source.kind,source.stock_capability,source.finance_capability,source.witness source_witness,receipt.command_id source_command_id
 FROM inventory_counts c JOIN inventory_quality_holds h ON h.id=c.quality_hold_id AND h.company_id=c.company_id AND h.branch_id=c.branch_id AND h.warehouse_id=c.warehouse_id
 JOIN inventory_quality_disposition_events e ON e.hold_id=h.id AND e.count_id=c.id AND e.action='request' AND e.actor_id=c.created_by
 JOIN command_receipts receipt ON receipt.operation='quality.hold.disposition.scrap' AND receipt.record_id=h.id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id AND receipt.result_json::jsonb->>'countId'=c.id AND e.id='quality-disposition-'||receipt.command_id AND c.id='quality-scrap-'||receipt.command_id
 JOIN (WITH RECURSIVE lineage AS (
 SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds
 UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
 JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
 JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
 WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)
 SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,
 COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,
 CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,
 jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness
 FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id
 LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) source ON source.id=h.id AND source.company_id=h.company_id
 WHERE c.created_by=c.prepared_by AND EXISTS(SELECT 1 FROM inventory_count_lines line WHERE line.count_id=c.id AND line.product_id=h.product_id AND line.snapshot_quantity_milli>line.counted_quantity_milli)
 AND NOT EXISTS(SELECT 1 FROM inventory_count_lines line WHERE line.count_id=c.id AND line.product_id<>h.product_id)
 AND (c.status IN ('rejected','cancelled') OR (h.disposition_count_id=c.id AND h.disposition_kind='scrap' AND h.disposition_quantity_milli>0 AND h.last_result='fail' AND h.status IN ('disposition_pending','disposed')))) source WHERE source.id=count.id AND source.company_id=count.company_id) FROM inventory_counts count JOIN holds hold ON hold.id=count.quality_hold_id
 UNION ALL SELECT 'initial-physical-count',count.id,jsonb_build_array(to_jsonb(count),
 (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM inventory_count_lines line WHERE line.count_id=count.id),
 (SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id) FROM inventory_count_lot_lines lot JOIN inventory_count_lines line ON line.id=lot.count_line_id WHERE line.count_id=count.id),
 (SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM inventory_count_decisions event WHERE event.count_id=count.id),
 (SELECT jsonb_agg(to_jsonb(move) ORDER BY move.id) FROM inventory_adjustment_moves move WHERE move.count_id=count.id)),
 NOT COALESCE(EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_initialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupCommandId' AND goods.operation='commerce.sales-goods-posting-setup.initialize' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupRequestHash'
 WHERE jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'kind'='initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source WHERE source.id=count.id AND source.company_id=count.company_id)
 AND EXISTS(SELECT 1 FROM (WITH terminals AS(
 SELECT 'count'::text kind,count.id,count.company_id,count.status,count.version,
 event.reviewed_version+1 terminal_version,command.command_id
 FROM inventory_counts count JOIN inventory_count_decisions event ON event.count_id=count.id
 JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=count.id AND command.actor_id=event.actor_id
 AND command.operation='inventory.count.'||event.action AND command.authority_json::jsonb->>'companyId'=count.company_id
 AND command.result_json::jsonb->>'status'=count.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text
 WHERE count.status IN ('posted','cancelled','rejected') AND event.action=CASE count.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END
 UNION ALL SELECT 'landed-cost',cost.id,cost.company_id,cost.status,cost.version,event.reviewed_version+1,command.command_id
 FROM inventory_landed_costs cost JOIN inventory_landed_cost_events event ON event.landed_cost_id=cost.id
 JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=cost.id AND command.actor_id=event.actor_id
 AND command.operation='inventory.landed_cost.'||event.action AND command.authority_json::jsonb->>'companyId'=cost.company_id
 AND command.result_json::jsonb->>'status'=cost.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text
 WHERE cost.status IN ('posted','cancelled','rejected') AND event.action=CASE cost.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END
 ) SELECT terminal.* FROM terminals terminal WHERE terminal.terminal_version<=terminal.version AND EXISTS(
 WITH RECURSIVE versions(version) AS(SELECT terminal.terminal_version UNION
 SELECT binding.next_version FROM versions JOIN (SELECT source.company_id,source.target_type,source.target_id,
 source.expected_target_version previous_version,source.expected_target_version+1 next_version,
 command.command_id,to_jsonb(event) event_image,to_jsonb(source) set_image
 FROM attachment_sets source JOIN attachment_events event ON event.company_id=source.company_id AND event.set_id=source.id AND event.action='set.bound'
 JOIN command_receipts command ON command.command_id=source.bound_command_id AND command.record_id=source.target_id AND command.actor_id=event.actor_id
 AND command.authority_json::jsonb->>'companyId'=source.company_id
 WHERE source.state='bound' AND event.details_json::jsonb->>'bindingId'=source.target_id AND
 ((command.operation='attachment.record.bind' AND source.component_kind='record' AND event.details_json::jsonb->>'bindingType'='record_document'
 AND command.result_json::jsonb->>'setId'=source.id AND command.result_json::jsonb->>'version'=(source.expected_target_version+1)::text)
 OR(command.operation='attachment.compatibility.bind' AND event.details_json::jsonb->>'bindingType'='legacy_upload_adapter'
 AND command.result_json::jsonb->>'attachmentSetId'=source.id AND command.result_json::jsonb->>'ownerVersion'=(source.expected_target_version+1)::text))) binding ON binding.previous_version=versions.version
 AND binding.company_id=terminal.company_id AND binding.target_id=terminal.id
 AND (terminal.kind='count' AND binding.target_type IN ('stock_count','inventory_stock_count') OR terminal.kind='landed-cost' AND binding.target_type='landed_cost')
 WHERE binding.next_version<=terminal.version) SELECT 1 FROM versions WHERE version=terminal.version)) terminal WHERE terminal.kind='count' AND terminal.id=count.id AND terminal.company_id=count.company_id AND terminal.status=count.status AND terminal.version=count.version),false)
 FROM inventory_counts count CROSS JOIN scope WHERE count.company_id=scope.company_id AND FALSE AND EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_initialPhysicalStockCount')) raw_marker WHERE raw_marker.id=count.id)
 UNION ALL SELECT 'initial-physical-stock',concat(stock.warehouse_id,':',stock.product_id),to_jsonb(stock),stock.quantity_milli<0 OR stock.value_minor<0
 FROM (SELECT * FROM commerce_stock) stock CROSS JOIN scope WHERE FALSE AND EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_initialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupCommandId' AND goods.operation='commerce.sales-goods-posting-setup.initialize' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupRequestHash'
 WHERE jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'kind'='initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source JOIN inventory_counts posted_count ON posted_count.id=source.id AND posted_count.company_id=source.company_id AND posted_count.status='posted' WHERE source.company_id=scope.company_id AND source.warehouse_id=stock.warehouse_id AND source.product_id=stock.product_id)
 UNION ALL SELECT 'stock-invalid',concat(stock.warehouse_id,':',stock.product_id),to_jsonb(stock),stock.quantity_milli<0 OR stock.value_minor<0 FROM (SELECT * FROM commerce_stock) stock WHERE EXISTS(SELECT 1 FROM orders o JOIN (SELECT native.* FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) line ON line.order_id=o.id WHERE o.warehouse_id=stock.warehouse_id AND line.product_id=stock.product_id) ORDER BY kind,id"#;
const READ_RD_SALES_PACKAGE_OBLIGATIONS_ECOMMERCE: NativeStatement = NativeStatement {
    kind: RD_SALES_PACKAGE_OBLIGATIONS_ECOMMERCE,
    sql: SQL_RD_SALES_PACKAGE_OBLIGATIONS_ECOMMERCE,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the pms package obligation read `inventory_rd_pms_package_obligations`.
pub const RD_PMS_PACKAGE_OBLIGATIONS: &str = "inventory_rd_pms_package_obligations";
const SQL_RD_PMS_PACKAGE_OBLIGATIONS: &str = r#"WITH scope AS (SELECT ?::text company_id)
    SELECT 'count' kind,c.id,c.version,c.status,c.net_value_minor amount FROM inventory_counts c,scope WHERE c.company_id=scope.company_id AND c.status NOT IN ('posted','cancelled','rejected')
    UNION ALL SELECT 'transfer',t.id,t.version,t.status,t.total_value_minor FROM inventory_transfers t,scope WHERE t.company_id=scope.company_id AND t.status NOT IN ('posted','cancelled','rejected')
    UNION ALL SELECT 'transit',t.id,t.version,t.status,0 FROM inventory_transit t,scope WHERE t.company_id=scope.company_id AND t.status NOT IN ('completed','cancelled')
    UNION ALL SELECT 'valuation',l.id,l.version,l.status,l.amount_minor FROM inventory_landed_costs l,scope WHERE l.company_id=scope.company_id AND l.status NOT IN ('posted','cancelled','rejected')
    UNION ALL SELECT 'stock',concat(s.warehouse_id,':',s.product_id),s.version,'invalid',s.quantity_milli FROM commerce_stock s,scope
      WHERE (s.quantity_milli<0 OR s.value_minor<0) AND EXISTS(SELECT 1 FROM (SELECT p.company_id,m.* FROM pms_stock_moves m JOIN pms_properties p ON p.id=m.property_id) m WHERE m.company_id=scope.company_id AND m.warehouse_id=s.warehouse_id AND m.product_id=s.product_id)
    ORDER BY kind,id"#;
const READ_RD_PMS_PACKAGE_OBLIGATIONS: NativeStatement = NativeStatement {
    kind: RD_PMS_PACKAGE_OBLIGATIONS,
    sql: SQL_RD_PMS_PACKAGE_OBLIGATIONS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the manufacturing package obligation read `inventory_rd_manufacturing_package_obligations`.
pub const RD_MANUFACTURING_PACKAGE_OBLIGATIONS: &str =
    "inventory_rd_manufacturing_package_obligations";
const SQL_RD_MANUFACTURING_PACKAGE_OBLIGATIONS: &str = r#"WITH scope AS(SELECT ?::text company_id,?::boolean full),orders AS MATERIALIZED(SELECT o.* FROM (SELECT o.*,COALESCE(valid.advanced,false) advanced,valid.id IS NOT NULL source_valid FROM manufacturing_orders o LEFT JOIN (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,
 jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness
 FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,
 jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness
 FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version
 JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id
 JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) valid ON valid.id=o.id AND valid.company_id=o.company_id) o,scope WHERE o.company_id=scope.company_id AND (scope.full OR o.advanced OR NOT o.source_valid)),footprint AS MATERIALIZED(SELECT source.* FROM (SELECT o.id order_id,o.company_id,o.warehouse_id,s.output_product_id product_id FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id AND s.company_id=o.company_id UNION SELECT o.id,o.company_id,o.warehouse_id,line.product_id FROM manufacturing_orders o JOIN manufacturing_specification_lines line ON line.specification_id=o.specification_id) source JOIN orders o ON o.id=source.order_id AND o.company_id=source.company_id)
 SELECT 'material-reservation' kind,r.id,to_jsonb(r)::text fact,true pending FROM (SELECT * FROM manufacturing_material_reservations) r JOIN orders o ON o.id=r.order_id WHERE r.quantity_milli>r.consumed_milli+r.released_milli
 UNION ALL SELECT 'stock',concat(s.warehouse_id,':',s.product_id),to_jsonb(s)::text,true FROM commerce_stock s WHERE (s.quantity_milli<0 OR s.value_minor<0) AND EXISTS(SELECT 1 FROM footprint source WHERE source.warehouse_id=s.warehouse_id AND source.product_id=s.product_id)
 UNION ALL SELECT 'lot',concat(b.warehouse_id,':',b.lot_id),to_jsonb(b)::text,true FROM inventory_lot_balances b JOIN inventory_lots lot ON lot.id=b.lot_id WHERE (b.quantity_milli<0 OR b.value_minor<0) AND EXISTS(SELECT 1 FROM footprint source WHERE source.company_id=lot.company_id AND source.warehouse_id=b.warehouse_id AND source.product_id=lot.product_id)
 UNION ALL SELECT 'count',c.id,to_jsonb(c)::text,true FROM inventory_counts c,scope WHERE scope.full AND c.company_id=scope.company_id AND c.status NOT IN ('posted','cancelled','rejected') AND NOT EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_manufacturingInitialPhysicalStockCount') UNION ALL SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_posInitialPhysicalStockCount') UNION ALL SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_serviceInitialPhysicalStockCount')) marker WHERE marker.id=c.id)
 UNION ALL SELECT 'manufacturing-initial-physical-count',c.id,jsonb_build_array(to_jsonb(c),
 (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM inventory_count_lines line WHERE line.count_id=c.id),
 (SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id) FROM inventory_count_lot_lines lot JOIN inventory_count_lines line ON line.id=lot.count_line_id WHERE line.count_id=c.id),
 (SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM inventory_count_decisions event WHERE event.count_id=c.id),
 (SELECT jsonb_agg(to_jsonb(move) ORDER BY move.id) FROM inventory_adjustment_moves move WHERE move.count_id=c.id))::text,
 NOT COALESCE(EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (SELECT r.* FROM command_receipts r WHERE
 (r.operation='commerce.manufacturing-posting-setup.initialize' AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='configured' AND r.result_json::jsonb->>'version'='1' AND r.authority_json::jsonb->>'companyId'=r.record_id)
 OR (r.operation='commerce.manufacturing-posting-setup.confirm-existing' AND jsonb_exists(r.result_json::jsonb,'_manufacturingExistingPostingSetup')
 AND r.authority_json::jsonb->>'companyId'=r.record_id AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='confirmed-existing' AND r.result_json::jsonb->>'version'='1'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'kind'='manufacturing-existing-posting-setup'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'companyId'=r.record_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'confirmationCommandId'=r.command_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'company_id'=r.record_id)) goods ON goods.command_id=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupCommandId' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupRequestHash'
 AND (goods.operation='commerce.manufacturing-posting-setup.initialize' OR goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'chart_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'chartId' AND goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'inventory_account_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'inventoryAccountId')
 WHERE NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'kind'='manufacturing-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source WHERE source.id=c.id AND source.company_id=c.company_id) AND EXISTS(SELECT 1 FROM (WITH terminals AS(
 SELECT 'count'::text kind,count.id,count.company_id,count.status,count.version,
 event.reviewed_version+1 terminal_version,command.command_id
 FROM inventory_counts count JOIN inventory_count_decisions event ON event.count_id=count.id
 JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=count.id AND command.actor_id=event.actor_id
 AND command.operation='inventory.count.'||event.action AND command.authority_json::jsonb->>'companyId'=count.company_id
 AND command.result_json::jsonb->>'status'=count.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text
 WHERE count.status IN ('posted','cancelled','rejected') AND event.action=CASE count.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END
 UNION ALL SELECT 'landed-cost',cost.id,cost.company_id,cost.status,cost.version,event.reviewed_version+1,command.command_id
 FROM inventory_landed_costs cost JOIN inventory_landed_cost_events event ON event.landed_cost_id=cost.id
 JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=cost.id AND command.actor_id=event.actor_id
 AND command.operation='inventory.landed_cost.'||event.action AND command.authority_json::jsonb->>'companyId'=cost.company_id
 AND command.result_json::jsonb->>'status'=cost.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text
 WHERE cost.status IN ('posted','cancelled','rejected') AND event.action=CASE cost.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END
 ) SELECT terminal.* FROM terminals terminal WHERE terminal.terminal_version<=terminal.version AND EXISTS(
 WITH RECURSIVE versions(version) AS(SELECT terminal.terminal_version UNION
 SELECT binding.next_version FROM versions JOIN (SELECT source.company_id,source.target_type,source.target_id,
 source.expected_target_version previous_version,source.expected_target_version+1 next_version,
 command.command_id,to_jsonb(event) event_image,to_jsonb(source) set_image
 FROM attachment_sets source JOIN attachment_events event ON event.company_id=source.company_id AND event.set_id=source.id AND event.action='set.bound'
 JOIN command_receipts command ON command.command_id=source.bound_command_id AND command.record_id=source.target_id AND command.actor_id=event.actor_id
 AND command.authority_json::jsonb->>'companyId'=source.company_id
 WHERE source.state='bound' AND event.details_json::jsonb->>'bindingId'=source.target_id AND
 ((command.operation='attachment.record.bind' AND source.component_kind='record' AND event.details_json::jsonb->>'bindingType'='record_document'
 AND command.result_json::jsonb->>'setId'=source.id AND command.result_json::jsonb->>'version'=(source.expected_target_version+1)::text)
 OR(command.operation='attachment.compatibility.bind' AND event.details_json::jsonb->>'bindingType'='legacy_upload_adapter'
 AND command.result_json::jsonb->>'attachmentSetId'=source.id AND command.result_json::jsonb->>'ownerVersion'=(source.expected_target_version+1)::text))) binding ON binding.previous_version=versions.version
 AND binding.company_id=terminal.company_id AND binding.target_id=terminal.id
 AND (terminal.kind='count' AND binding.target_type IN ('stock_count','inventory_stock_count') OR terminal.kind='landed-cost' AND binding.target_type='landed_cost')
 WHERE binding.next_version<=terminal.version) SELECT 1 FROM versions WHERE version=terminal.version)) terminal WHERE terminal.kind='count' AND terminal.id=c.id AND terminal.company_id=c.company_id AND terminal.status=c.status AND terminal.version=c.version),false)
 FROM inventory_counts c,scope WHERE scope.full AND c.company_id=scope.company_id AND EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_manufacturingInitialPhysicalStockCount')) marker WHERE marker.id=c.id)
 UNION ALL SELECT 'manufacturing-initial-stock',concat(stock.warehouse_id,':',stock.product_id),to_jsonb(stock)::text,stock.quantity_milli<0 OR stock.value_minor<0 FROM commerce_stock stock,scope WHERE scope.full AND EXISTS(SELECT 1 FROM (SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (SELECT r.* FROM command_receipts r WHERE
 (r.operation='commerce.manufacturing-posting-setup.initialize' AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='configured' AND r.result_json::jsonb->>'version'='1' AND r.authority_json::jsonb->>'companyId'=r.record_id)
 OR (r.operation='commerce.manufacturing-posting-setup.confirm-existing' AND jsonb_exists(r.result_json::jsonb,'_manufacturingExistingPostingSetup')
 AND r.authority_json::jsonb->>'companyId'=r.record_id AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='confirmed-existing' AND r.result_json::jsonb->>'version'='1'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'kind'='manufacturing-existing-posting-setup'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'companyId'=r.record_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'confirmationCommandId'=r.command_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'company_id'=r.record_id)) goods ON goods.command_id=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupCommandId' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupRequestHash'
 AND (goods.operation='commerce.manufacturing-posting-setup.initialize' OR goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'chart_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'chartId' AND goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'inventory_account_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'inventoryAccountId')
 WHERE NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'kind'='manufacturing-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1) source JOIN inventory_counts posted ON posted.id=source.id AND posted.company_id=source.company_id AND posted.status='posted' WHERE source.company_id=scope.company_id AND source.warehouse_id=stock.warehouse_id AND source.product_id=stock.product_id)
 UNION ALL SELECT 'transfer',t.id,to_jsonb(t)::text,true FROM inventory_transfers t,scope WHERE scope.full AND t.company_id=scope.company_id AND t.status NOT IN ('posted','cancelled','rejected')
 UNION ALL SELECT 'transit',t.id,to_jsonb(t)::text,true FROM inventory_transit t,scope WHERE scope.full AND t.company_id=scope.company_id AND t.status NOT IN ('completed','cancelled')
 UNION ALL SELECT 'valuation',l.id,to_jsonb(l)::text,true FROM inventory_landed_costs l,scope WHERE scope.full AND l.company_id=scope.company_id AND l.status NOT IN ('posted','cancelled','rejected') ORDER BY kind,id"#;
const READ_RD_MANUFACTURING_PACKAGE_OBLIGATIONS: NativeStatement = NativeStatement {
    kind: RD_MANUFACTURING_PACKAGE_OBLIGATIONS,
    sql: SQL_RD_MANUFACTURING_PACKAGE_OBLIGATIONS,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the executive metric read: inventory `inventory_rd_executive_metric_inventory`.
pub const RD_EXECUTIVE_METRIC_INVENTORY: &str = "inventory_rd_executive_metric_inventory";
const SQL_RD_EXECUTIVE_METRIC_INVENTORY: &str = r#"SELECT w.name label,count(*)::text value FROM commerce_stock s JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id WHERE w.company_id=? AND s.quantity_milli>0 GROUP BY w.id,w.name ORDER BY 1"#;
const READ_RD_EXECUTIVE_METRIC_INVENTORY: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_METRIC_INVENTORY,
    sql: SQL_RD_EXECUTIVE_METRIC_INVENTORY,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the executive metric read: available-stock by product `inventory_rd_executive_metric_available_stock_product`.
pub const RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_PRODUCT: &str =
    "inventory_rd_executive_metric_available_stock_product";
const SQL_RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_PRODUCT: &str = r#"WITH reservations AS (
  SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli
  FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  ), positions AS (
        SELECT w.id warehouse_id,w.name warehouse_name,w.branch_id,p.id product_id,p.sku,p.name product_name,p.unit,
          p.id group_id,p.sku||' · '||p.name group_label,
          GREATEST(s.quantity_milli::numeric-GREATEST(COALESCE(r.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0) available_milli
        FROM commerce_stock s
        JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id AND w.company_id=? AND w.status='active'
        JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=s.product_id AND p.company_id=w.company_id AND p.status='active'
        LEFT JOIN reservations r ON r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id
        WHERE (?::text IS NULL OR w.branch_id=?)
      )
      SELECT min(group_label) label,unit,sum(available_milli)::text value FROM positions
      WHERE available_milli>0
      GROUP BY group_id,unit ORDER BY 1,2 LIMIT 101"#;
const READ_RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_PRODUCT: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_PRODUCT,
    sql: SQL_RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_PRODUCT,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the executive metric read: available-stock by warehouse `inventory_rd_executive_metric_available_stock_warehouse`.
pub const RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_WAREHOUSE: &str =
    "inventory_rd_executive_metric_available_stock_warehouse";
const SQL_RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_WAREHOUSE: &str = r#"WITH reservations AS (
  SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli
  FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  ), positions AS (
        SELECT w.id warehouse_id,w.name warehouse_name,w.branch_id,p.id product_id,p.sku,p.name product_name,p.unit,
          w.id group_id,w.name group_label,
          GREATEST(s.quantity_milli::numeric-GREATEST(COALESCE(r.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0) available_milli
        FROM commerce_stock s
        JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id AND w.company_id=? AND w.status='active'
        JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=s.product_id AND p.company_id=w.company_id AND p.status='active'
        LEFT JOIN reservations r ON r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id
        WHERE (?::text IS NULL OR w.branch_id=?)
      )
      SELECT min(group_label) label,unit,sum(available_milli)::text value FROM positions
      WHERE available_milli>0
      GROUP BY group_id,unit ORDER BY 1,2 LIMIT 101"#;
const READ_RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_WAREHOUSE: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_WAREHOUSE,
    sql: SQL_RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_WAREHOUSE,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the executive metric read: available-stock default breakdown `inventory_rd_executive_metric_available_stock_default`.
pub const RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_DEFAULT: &str =
    "inventory_rd_executive_metric_available_stock_default";
const SQL_RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_DEFAULT: &str = r#"WITH reservations AS (
  SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli
  FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  ), positions AS (
        SELECT w.id warehouse_id,w.name warehouse_name,w.branch_id,p.id product_id,p.sku,p.name product_name,p.unit,
          p.id||':'||w.id group_id,p.sku||' · '||p.name||' · '||w.name group_label,
          GREATEST(s.quantity_milli::numeric-GREATEST(COALESCE(r.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0) available_milli
        FROM commerce_stock s
        JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id AND w.company_id=? AND w.status='active'
        JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=s.product_id AND p.company_id=w.company_id AND p.status='active'
        LEFT JOIN reservations r ON r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id
        WHERE (?::text IS NULL OR w.branch_id=?)
      )
      SELECT min(group_label) label,unit,sum(available_milli)::text value FROM positions
      WHERE available_milli>0
      GROUP BY group_id,unit ORDER BY 1,2 LIMIT 101"#;
const READ_RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_DEFAULT: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_DEFAULT,
    sql: SQL_RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_DEFAULT,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the executive metric read: inventory-shortages by product `inventory_rd_executive_metric_shortages_product`.
pub const RD_EXECUTIVE_METRIC_SHORTAGES_PRODUCT: &str =
    "inventory_rd_executive_metric_shortages_product";
const SQL_RD_EXECUTIVE_METRIC_SHORTAGES_PRODUCT: &str = r#"WITH reservations AS (
  SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli
  FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  ), positions AS (
        SELECT r.id,r.version,w.id warehouse_id,w.name warehouse_name,p.id product_id,p.sku,p.name product_name,p.unit,
          r.current_reorder_point_milli::numeric reorder_point_milli,
          GREATEST(COALESCE(s.quantity_milli,0)::numeric-GREATEST(COALESCE(res.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0) available_milli,
          p.id group_id,p.sku||' · '||p.name group_label
        FROM inventory_reorder_policies r
        JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=r.warehouse_id AND w.company_id=r.company_id AND w.status='active'
        JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=r.product_id AND p.company_id=r.company_id AND p.status='active'
        LEFT JOIN commerce_stock s ON s.warehouse_id=w.id AND s.product_id=p.id
        LEFT JOIN reservations res ON res.warehouse_id=w.id AND res.product_id=p.id
        WHERE r.company_id=? AND r.current_reorder_point_milli IS NOT NULL AND r.retired_at IS NULL
          AND (?::text IS NULL OR w.branch_id=?)
      )
      SELECT min(group_label) label,count(*) FILTER(WHERE available_milli<reorder_point_milli)::text value,count(*)::text configured_count
      FROM positions GROUP BY group_id ORDER BY label LIMIT 101"#;
const READ_RD_EXECUTIVE_METRIC_SHORTAGES_PRODUCT: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_METRIC_SHORTAGES_PRODUCT,
    sql: SQL_RD_EXECUTIVE_METRIC_SHORTAGES_PRODUCT,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the executive metric read: inventory-shortages by warehouse `inventory_rd_executive_metric_shortages_warehouse`.
pub const RD_EXECUTIVE_METRIC_SHORTAGES_WAREHOUSE: &str =
    "inventory_rd_executive_metric_shortages_warehouse";
const SQL_RD_EXECUTIVE_METRIC_SHORTAGES_WAREHOUSE: &str = r#"WITH reservations AS (
  SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli
  FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  ), positions AS (
        SELECT r.id,r.version,w.id warehouse_id,w.name warehouse_name,p.id product_id,p.sku,p.name product_name,p.unit,
          r.current_reorder_point_milli::numeric reorder_point_milli,
          GREATEST(COALESCE(s.quantity_milli,0)::numeric-GREATEST(COALESCE(res.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0) available_milli,
          w.id group_id,w.name group_label
        FROM inventory_reorder_policies r
        JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=r.warehouse_id AND w.company_id=r.company_id AND w.status='active'
        JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=r.product_id AND p.company_id=r.company_id AND p.status='active'
        LEFT JOIN commerce_stock s ON s.warehouse_id=w.id AND s.product_id=p.id
        LEFT JOIN reservations res ON res.warehouse_id=w.id AND res.product_id=p.id
        WHERE r.company_id=? AND r.current_reorder_point_milli IS NOT NULL AND r.retired_at IS NULL
          AND (?::text IS NULL OR w.branch_id=?)
      )
      SELECT min(group_label) label,count(*) FILTER(WHERE available_milli<reorder_point_milli)::text value,count(*)::text configured_count
      FROM positions GROUP BY group_id ORDER BY label LIMIT 101"#;
const READ_RD_EXECUTIVE_METRIC_SHORTAGES_WAREHOUSE: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_METRIC_SHORTAGES_WAREHOUSE,
    sql: SQL_RD_EXECUTIVE_METRIC_SHORTAGES_WAREHOUSE,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the executive metric read: inventory-shortages default breakdown `inventory_rd_executive_metric_shortages_default`.
pub const RD_EXECUTIVE_METRIC_SHORTAGES_DEFAULT: &str =
    "inventory_rd_executive_metric_shortages_default";
const SQL_RD_EXECUTIVE_METRIC_SHORTAGES_DEFAULT: &str = r#"WITH reservations AS (
  SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli
  FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  ), positions AS (
        SELECT r.id,r.version,w.id warehouse_id,w.name warehouse_name,p.id product_id,p.sku,p.name product_name,p.unit,
          r.current_reorder_point_milli::numeric reorder_point_milli,
          GREATEST(COALESCE(s.quantity_milli,0)::numeric-GREATEST(COALESCE(res.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0) available_milli,
          'all' group_id,'Inventory shortages' group_label
        FROM inventory_reorder_policies r
        JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=r.warehouse_id AND w.company_id=r.company_id AND w.status='active'
        JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=r.product_id AND p.company_id=r.company_id AND p.status='active'
        LEFT JOIN commerce_stock s ON s.warehouse_id=w.id AND s.product_id=p.id
        LEFT JOIN reservations res ON res.warehouse_id=w.id AND res.product_id=p.id
        WHERE r.company_id=? AND r.current_reorder_point_milli IS NOT NULL AND r.retired_at IS NULL
          AND (?::text IS NULL OR w.branch_id=?)
      )
      SELECT min(group_label) label,count(*) FILTER(WHERE available_milli<reorder_point_milli)::text value,count(*)::text configured_count
      FROM positions GROUP BY group_id ORDER BY label LIMIT 101"#;
const READ_RD_EXECUTIVE_METRIC_SHORTAGES_DEFAULT: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_METRIC_SHORTAGES_DEFAULT,
    sql: SQL_RD_EXECUTIVE_METRIC_SHORTAGES_DEFAULT,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the executive metric read: inventory-movements by movement-type `inventory_rd_executive_metric_movements_movement_type`.
pub const RD_EXECUTIVE_METRIC_MOVEMENTS_MOVEMENT_TYPE: &str =
    "inventory_rd_executive_metric_movements_movement_type";
const SQL_RD_EXECUTIVE_METRIC_MOVEMENTS_MOVEMENT_TYPE: &str = r#"SELECT l.source_type label,p.unit,sum(l.quantity_milli::numeric)::text value
      FROM inventory_ledger l
      JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=l.warehouse_id AND w.company_id=?
      JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=l.product_id AND p.company_id=w.company_id
      WHERE (?::text IS NULL OR w.branch_id=?) AND l.movement_date BETWEEN ? AND ? AND l.quantity_milli<>0
      GROUP BY 1,p.unit ORDER BY 1,2 LIMIT 101"#;
const READ_RD_EXECUTIVE_METRIC_MOVEMENTS_MOVEMENT_TYPE: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_METRIC_MOVEMENTS_MOVEMENT_TYPE,
    sql: SQL_RD_EXECUTIVE_METRIC_MOVEMENTS_MOVEMENT_TYPE,
    bind_count: 5,
    scope: "holding",
};

/// Native successor of the executive metric read: inventory-movements by warehouse `inventory_rd_executive_metric_movements_warehouse`.
pub const RD_EXECUTIVE_METRIC_MOVEMENTS_WAREHOUSE: &str =
    "inventory_rd_executive_metric_movements_warehouse";
const SQL_RD_EXECUTIVE_METRIC_MOVEMENTS_WAREHOUSE: &str = r#"SELECT w.name label,p.unit,sum(l.quantity_milli::numeric)::text value
      FROM inventory_ledger l
      JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=l.warehouse_id AND w.company_id=?
      JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=l.product_id AND p.company_id=w.company_id
      WHERE (?::text IS NULL OR w.branch_id=?) AND l.movement_date BETWEEN ? AND ? AND l.quantity_milli<>0
      GROUP BY 1,p.unit ORDER BY 1,2 LIMIT 101"#;
const READ_RD_EXECUTIVE_METRIC_MOVEMENTS_WAREHOUSE: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_METRIC_MOVEMENTS_WAREHOUSE,
    sql: SQL_RD_EXECUTIVE_METRIC_MOVEMENTS_WAREHOUSE,
    bind_count: 5,
    scope: "holding",
};

/// Native successor of the executive metric read: inventory-movements by unit `inventory_rd_executive_metric_movements_unit`.
pub const RD_EXECUTIVE_METRIC_MOVEMENTS_UNIT: &str = "inventory_rd_executive_metric_movements_unit";
const SQL_RD_EXECUTIVE_METRIC_MOVEMENTS_UNIT: &str = r#"SELECT p.unit label,p.unit,sum(l.quantity_milli::numeric)::text value
      FROM inventory_ledger l
      JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=l.warehouse_id AND w.company_id=?
      JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=l.product_id AND p.company_id=w.company_id
      WHERE (?::text IS NULL OR w.branch_id=?) AND l.movement_date BETWEEN ? AND ? AND l.quantity_milli<>0
      GROUP BY 1,p.unit ORDER BY 1,2 LIMIT 101"#;
const READ_RD_EXECUTIVE_METRIC_MOVEMENTS_UNIT: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_METRIC_MOVEMENTS_UNIT,
    sql: SQL_RD_EXECUTIVE_METRIC_MOVEMENTS_UNIT,
    bind_count: 5,
    scope: "holding",
};

/// Native successor of the executive metric read: inventory-movements default breakdown `inventory_rd_executive_metric_movements_default`.
pub const RD_EXECUTIVE_METRIC_MOVEMENTS_DEFAULT: &str =
    "inventory_rd_executive_metric_movements_default";
const SQL_RD_EXECUTIVE_METRIC_MOVEMENTS_DEFAULT: &str = r#"SELECT substring(l.movement_date,1,7) label,p.unit,sum(l.quantity_milli::numeric)::text value
      FROM inventory_ledger l
      JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=l.warehouse_id AND w.company_id=?
      JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=l.product_id AND p.company_id=w.company_id
      WHERE (?::text IS NULL OR w.branch_id=?) AND l.movement_date BETWEEN ? AND ? AND l.quantity_milli<>0
      GROUP BY 1,p.unit ORDER BY 1,2 LIMIT 101"#;
const READ_RD_EXECUTIVE_METRIC_MOVEMENTS_DEFAULT: NativeStatement = NativeStatement {
    kind: RD_EXECUTIVE_METRIC_MOVEMENTS_DEFAULT,
    sql: SQL_RD_EXECUTIVE_METRIC_MOVEMENTS_DEFAULT,
    bind_count: 5,
    scope: "holding",
};

/// Native successor of the calendar transit read: unenforced scope `inventory_rd_calendar_transit_plain`.
pub const RD_CALENDAR_TRANSIT_PLAIN: &str = "inventory_rd_calendar_transit_plain";
const SQL_RD_CALENDAR_TRANSIT_PLAIN: &str = r#"SELECT d.id,t.number,d.due_date,d.status,d.version,d.target_branch_id FROM inventory_transit d JOIN inventory_transfers t ON t.id=d.transfer_id AND t.company_id=d.company_id AND t.source_warehouse_id=d.source_warehouse_id AND t.target_warehouse_id=d.target_warehouse_id AND t.source_branch_id=d.source_branch_id AND t.target_branch_id=d.target_branch_id AND t.delivery_mode='transit' WHERE d.company_id=? AND (?::text IS NULL OR d.source_branch_id=? OR d.target_branch_id=?) AND (d.source_branch_id IN (SELECT jsonb_array_elements_text(?::jsonb)) OR d.target_branch_id IN (SELECT jsonb_array_elements_text(?::jsonb))) AND d.due_date>=? AND d.due_date<? AND d.status NOT IN ('completed','cancelled') AND (?='team' OR d.created_by=? OR d.approved_by=? OR d.dispatched_by=?) AND (?::text IS NULL OR d.created_by IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=d.company_id)) AND (?='' OR t.number ILIKE '%'||?||'%')  ORDER BY d.id LIMIT ?"#;
const READ_RD_CALENDAR_TRANSIT_PLAIN: NativeStatement = NativeStatement {
    kind: RD_CALENDAR_TRANSIT_PLAIN,
    sql: SQL_RD_CALENDAR_TRANSIT_PLAIN,
    bind_count: 17,
    scope: "holding",
};

/// Native successor of the calendar transit read: enforced purchased-capability and assignment scope `inventory_rd_calendar_transit_enforced`.
pub const RD_CALENDAR_TRANSIT_ENFORCED: &str = "inventory_rd_calendar_transit_enforced";
const SQL_RD_CALENDAR_TRANSIT_ENFORCED: &str = r#"WITH transit_calendar_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT d.id,t.number,d.due_date,d.status,d.version,d.target_branch_id FROM inventory_transit d JOIN inventory_transfers t ON t.id=d.transfer_id AND t.company_id=d.company_id AND t.source_warehouse_id=d.source_warehouse_id AND t.target_warehouse_id=d.target_warehouse_id AND t.source_branch_id=d.source_branch_id AND t.target_branch_id=d.target_branch_id AND t.delivery_mode='transit' CROSS JOIN transit_calendar_clock CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) transit_calendar_scope WHERE d.company_id=? AND (?::text IS NULL OR d.source_branch_id=? OR d.target_branch_id=?) AND (d.source_branch_id IN (SELECT jsonb_array_elements_text(?::jsonb)) OR d.target_branch_id IN (SELECT jsonb_array_elements_text(?::jsonb))) AND d.due_date>=? AND d.due_date<? AND d.status NOT IN ('completed','cancelled') AND (?='team' OR d.created_by=? OR d.approved_by=? OR d.dispatched_by=?) AND (?::text IS NULL OR d.created_by IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=d.company_id)) AND (?='' OR t.number ILIKE '%'||?||'%')  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=d.company_id AND starts_at<=transit_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=d.company_id AND retained_at<=transit_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=transit_calendar_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=transit_calendar_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=transit_calendar_scope.department_id)) ORDER BY d.id LIMIT ?"#;
const READ_RD_CALENDAR_TRANSIT_ENFORCED: NativeStatement = NativeStatement {
    kind: RD_CALENDAR_TRANSIT_ENFORCED,
    sql: SQL_RD_CALENDAR_TRANSIT_ENFORCED,
    bind_count: 22,
    scope: "holding",
};

/// Native successor of the attachment current-assignment read: no authority, no hr appointment `inventory_rd_attachment_current_plain`.
pub const RD_ATTACHMENT_CURRENT_PLAIN: &str = "inventory_rd_attachment_current_plain";
const SQL_RD_ATTACHMENT_CURRENT_PLAIN: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const READ_RD_ATTACHMENT_CURRENT_PLAIN: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_CURRENT_PLAIN,
    sql: SQL_RD_ATTACHMENT_CURRENT_PLAIN,
    bind_count: 19,
    scope: "holding",
};

/// Native successor of the attachment current-assignment read: authority, no hr appointment `inventory_rd_attachment_current_authority`.
pub const RD_ATTACHMENT_CURRENT_AUTHORITY: &str = "inventory_rd_attachment_current_authority";
const SQL_RD_ATTACHMENT_CURRENT_AUTHORITY: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const READ_RD_ATTACHMENT_CURRENT_AUTHORITY: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_CURRENT_AUTHORITY,
    sql: SQL_RD_ATTACHMENT_CURRENT_AUTHORITY,
    bind_count: 25,
    scope: "holding",
};

/// Native successor of the attachment current-assignment read: no authority, hr appointment `inventory_rd_attachment_current_hr`.
pub const RD_ATTACHMENT_CURRENT_HR: &str = "inventory_rd_attachment_current_hr";
const SQL_RD_ATTACHMENT_CURRENT_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const READ_RD_ATTACHMENT_CURRENT_HR: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_CURRENT_HR,
    sql: SQL_RD_ATTACHMENT_CURRENT_HR,
    bind_count: 23,
    scope: "holding",
};

/// Native successor of the attachment current-assignment read: authority and hr appointment `inventory_rd_attachment_current_authority_hr`.
pub const RD_ATTACHMENT_CURRENT_AUTHORITY_HR: &str = "inventory_rd_attachment_current_authority_hr";
const SQL_RD_ATTACHMENT_CURRENT_AUTHORITY_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const READ_RD_ATTACHMENT_CURRENT_AUTHORITY_HR: NativeStatement = NativeStatement {
    kind: RD_ATTACHMENT_CURRENT_AUTHORITY_HR,
    sql: SQL_RD_ATTACHMENT_CURRENT_AUTHORITY_HR,
    bind_count: 29,
    scope: "holding",
};

pub fn read_statement(kind: &str) -> Option<&'static NativeStatement> {
    match kind {
        RD_POS_STARTUP_INVENTORY_STATE => Some(&READ_POS_STARTUP_INVENTORY_STATE),
        RD_WORKFLOW_DOCUMENT_STOCK_COUNT => Some(&READ_WORKFLOW_DOCUMENT_STOCK_COUNT),
        RD_WORKFLOW_DOCUMENT_TRANSFER => Some(&READ_WORKFLOW_DOCUMENT_TRANSFER),
        RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT => Some(&READ_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT),
        RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER => Some(&READ_WORKFLOW_DOCUMENT_PAGE_TRANSFER),
        RD_LEDGER_SUPPLEMENT_ROWS => Some(&READ_LEDGER_SUPPLEMENT),
        RD_LOT_BALANCE_SUPPLEMENT_ROWS => Some(&READ_LOT_BALANCE_SUPPLEMENT),
        RD_LEDGER_SUPPLEMENT_ROW => Some(&READ_LEDGER_SUPPLEMENT_ROW),
        RD_LOT_SUPPLEMENT_ROW => Some(&READ_LOT_SUPPLEMENT_ROW),
        RD_STOCK_SUPPLEMENT_ROW => Some(&READ_STOCK_SUPPLEMENT_ROW),
        RD_STOCK_COUNT_ROW => Some(&READ_STOCK_COUNT_ROW),
        RD_HOSPITALITY_ADDON_POS_RESTAURANT => Some(&READ_HOSPITALITY_ADDON_POS_RESTAURANT),
        RD_HOSPITALITY_ADDON_POS_HOTEL => Some(&READ_HOSPITALITY_ADDON_POS_HOTEL),
        RD_HOSPITALITY_ADDON_PMS_MINIBAR => Some(&READ_HOSPITALITY_ADDON_PMS_MINIBAR),
        RD_POS_PACKAGE_RESERVATIONS => Some(&READ_POS_PACKAGE_RESERVATIONS),
        RD_POS_PACKAGE_FACTS => Some(&READ_POS_PACKAGE_FACTS),
        RD_LANDED_ATTACHMENT_FILE_SCOPE => Some(&READ_LANDED_ATTACHMENT_FILE_SCOPE),
        RD_COUNT_SOURCE_ROW => Some(&READ_COUNT_SOURCE_ROW),
        RD_SERVICE_INITIAL_COUNT_ROW => Some(&READ_SERVICE_INITIAL_COUNT_ROW),
        RD_COUNT_STATUS => Some(&READ_COUNT_STATUS),
        RD_SERVICE_COUNT_PERSISTED => Some(&READ_SERVICE_COUNT_PERSISTED),
        RD_PURCHASE_REPLAY => Some(&READ_PURCHASE_REPLAY),
        RD_COMMAND_REPLAY => Some(&READ_COMMAND_REPLAY),
        RD_LOT_BALANCE_VERSION => Some(&READ_LOT_BALANCE_VERSION),
        RD_TRANSFER_STATUS => Some(&READ_TRANSFER_STATUS),
        RD_STOCK_COUNT_DELTAS => Some(&READ_STOCK_COUNT_DELTAS),
        RD_ACTIVE_RESERVATIONS_TOTAL => Some(&READ_ACTIVE_RESERVATIONS_TOTAL),
        RD_LEDGER_MOVEMENT_AFTER => Some(&READ_LEDGER_MOVEMENT_AFTER),
        RD_ATTACHMENT_OPERATIONAL_TRANSFER => Some(&READ_ATTACHMENT_OPERATIONAL_TRANSFER),
        RD_TRANSIT_ATTACHMENT_DESCRIPTOR => Some(&READ_TRANSIT_ATTACHMENT_DESCRIPTOR),
        RD_ATTACHMENT_DESCRIPTOR_LANDED_COST => Some(&READ_ATTACHMENT_DESCRIPTOR_LANDED_COST),
        RD_ATTACHMENT_DESCRIPTOR_STOCK_COUNT => Some(&READ_ATTACHMENT_DESCRIPTOR_STOCK_COUNT),
        RD_ATTACHMENT_DESCRIPTOR_TRANSFER => Some(&READ_ATTACHMENT_DESCRIPTOR_TRANSFER),
        RD_ATTACHMENT_DESCRIPTOR_TRANSIT => Some(&READ_ATTACHMENT_DESCRIPTOR_TRANSIT),
        RD_ATTACHMENT_DESCRIPTOR_LOT => Some(&READ_ATTACHMENT_DESCRIPTOR_LOT),
        RD_COMMERCE_ATTACHMENT_STOCK_IMAGE => Some(&READ_COMMERCE_ATTACHMENT_STOCK_IMAGE),
        RD_IN_TRANSIT_CURRENCY_TOTALS => Some(&READ_IN_TRANSIT_CURRENCY_TOTALS),
        RD_FULFILLMENT_LOT_ALLOCATION => Some(&READ_FULFILLMENT_LOT_ALLOCATION),
        RD_ORDER_RESERVATIONS_BY_LINE => Some(&READ_ORDER_RESERVATIONS_BY_LINE),
        RD_LOT_BALANCE_BY_LOT_WAREHOUSE => Some(&READ_LOT_BALANCE_BY_LOT_WAREHOUSE),
        RD_TRANSIT_EVENTS_WITH_RESOLUTION => Some(&READ_TRANSIT_EVENTS_WITH_RESOLUTION),
        RD_POSTED_TRANSIT_TRANSFER => Some(&READ_POSTED_TRANSIT_TRANSFER),
        RD_TRANSFER_BY_ID => Some(&READ_TRANSFER_BY_ID),
        RD_TRANSIT_DISPATCH_LINES => Some(&READ_TRANSIT_DISPATCH_LINES),
        RD_LANDED_COST_DETAIL_LINES => Some(&READ_LANDED_COST_DETAIL_LINES),
        RD_LANDED_COST_DETAIL_LOTS => Some(&READ_LANDED_COST_DETAIL_LOTS),
        RD_LANDED_COST_DETAIL_EVENTS => Some(&READ_LANDED_COST_DETAIL_EVENTS),
        RD_TRANSIT_DETAIL_LOTS => Some(&READ_TRANSIT_DETAIL_LOTS),
        RD_SELECTABLE_TRANSIT_LOTS => Some(&READ_SELECTABLE_TRANSIT_LOTS),
        RD_COUNT_ATTACHMENT_IMAGE => Some(&READ_COUNT_ATTACHMENT_IMAGE),
        RD_COUNT_ATTACHMENT_QUALITY_IMAGE => Some(&READ_COUNT_ATTACHMENT_QUALITY_IMAGE),
        RD_ATTACHMENT_QUALITY_IMAGE => Some(&READ_ATTACHMENT_QUALITY_IMAGE),
        RD_ATTACHMENT_LOT_IMAGE => Some(&READ_ATTACHMENT_LOT_IMAGE),
        RD_ATTACHMENT_MANUFACTURING_COUNT_IMAGE => Some(&READ_ATTACHMENT_MANUFACTURING_COUNT_IMAGE),
        RD_STOCK_HISTORY_EXISTS => Some(&READ_STOCK_HISTORY_EXISTS),
        RD_COUNT_RECORD_EXISTS => Some(&READ_COUNT_RECORD_EXISTS),
        RD_COUNT_MARKED_EXISTS => Some(&READ_COUNT_MARKED_EXISTS),
        RD_INITIAL_COUNT_SOURCE_PROOF => Some(&READ_INITIAL_COUNT_SOURCE_PROOF),
        RD_POS_COUNT_SOURCE_PROOF => Some(&READ_POS_COUNT_SOURCE_PROOF),
        RD_MANUFACTURING_COUNT_SOURCE_IMAGE => Some(&READ_MANUFACTURING_COUNT_SOURCE_IMAGE),
        RD_MANUFACTURING_COUNT_SOURCE_PROOF => Some(&READ_MANUFACTURING_COUNT_SOURCE_PROOF),
        INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT)
        }
        INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT)
        }
        INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT)
        }
        INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT)
        }
        INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE)
        }
        INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE)
        }
        INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE)
        }
        INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE)
        }
        INVENTORY_RD_COUNT_HISTORY_LIST_CONTEXTLESS => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_LIST_CONTEXTLESS)
        }
        INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT)
        }
        INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT)
        }
        INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE)
        }
        INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE => {
            Some(&READ_INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE)
        }
        INVENTORY_RD_COUNT_INITIAL_DESTINATIONS => {
            Some(&READ_INVENTORY_RD_COUNT_INITIAL_DESTINATIONS)
        }
        INVENTORY_RD_TRANSIT_SCOPED => Some(&READ_INVENTORY_RD_TRANSIT_SCOPED),
        INVENTORY_RD_TRANSIT_LIST => Some(&READ_INVENTORY_RD_TRANSIT_LIST),
        INVENTORY_RD_TRANSIT_LINES => Some(&READ_INVENTORY_RD_TRANSIT_LINES),
        INVENTORY_RD_LANDED_ATTACHMENT_IMAGE => Some(&READ_INVENTORY_RD_LANDED_ATTACHMENT_IMAGE),
        INVENTORY_RD_LANDED_SOURCE => Some(&READ_INVENTORY_RD_LANDED_SOURCE),
        INVENTORY_RD_QUALITY_COUNT_SOURCE => Some(&READ_INVENTORY_RD_QUALITY_COUNT_SOURCE),
        INVENTORY_RD_QUALITY_PRODUCT_ENTRY => Some(&READ_INVENTORY_RD_QUALITY_PRODUCT_ENTRY),
        INVENTORY_RD_POS_COUNT_SOURCE_IMAGE => Some(&READ_INVENTORY_RD_POS_COUNT_SOURCE_IMAGE),
        INVENTORY_RD_INITIAL_ENTRY_INITIAL_HISTORY => {
            Some(&READ_INVENTORY_RD_INITIAL_ENTRY_INITIAL_HISTORY)
        }
        INVENTORY_RD_INITIAL_ENTRY_INITIAL_NEW => {
            Some(&READ_INVENTORY_RD_INITIAL_ENTRY_INITIAL_NEW)
        }
        INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_HISTORY => {
            Some(&READ_INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_HISTORY)
        }
        INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_NEW => {
            Some(&READ_INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_NEW)
        }
        INVENTORY_RD_INITIAL_ENTRY_POS_HISTORY => {
            Some(&READ_INVENTORY_RD_INITIAL_ENTRY_POS_HISTORY)
        }
        INVENTORY_RD_INITIAL_ENTRY_POS_NEW => Some(&READ_INVENTORY_RD_INITIAL_ENTRY_POS_NEW),
        INVENTORY_RD_INITIAL_ENTRY_SERVICE_HISTORY => {
            Some(&READ_INVENTORY_RD_INITIAL_ENTRY_SERVICE_HISTORY)
        }
        INVENTORY_RD_INITIAL_ENTRY_SERVICE_NEW => {
            Some(&READ_INVENTORY_RD_INITIAL_ENTRY_SERVICE_NEW)
        }
        INVENTORY_RD_COUNT_SCOPE_ALLOWED => Some(&READ_INVENTORY_RD_COUNT_SCOPE_ALLOWED),
        INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED => {
            Some(&READ_INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED)
        }
        INVENTORY_RD_TRANSFER_SCOPE_ALLOWED => Some(&READ_INVENTORY_RD_TRANSFER_SCOPE_ALLOWED),
        RD_SERVICE_COUNT_SOURCE_PROOF => Some(&READ_SERVICE_COUNT_SOURCE_PROOF),
        RD_SERVICE_COUNT_SOURCE_IMAGE => Some(&READ_SERVICE_COUNT_SOURCE_IMAGE),
        RD_COUNT_SCOPED => Some(&READ_COUNT_SCOPED),
        RD_COUNT_LINES => Some(&READ_COUNT_LINES),
        RD_COUNT_DECISIONS => Some(&READ_COUNT_DECISIONS),
        RD_COMMERCE_STOCK_RESERVATIONS => Some(&READ_COMMERCE_STOCK_RESERVATIONS),
        RD_COMMERCE_LEDGER_HEAD => Some(&READ_COMMERCE_LEDGER_HEAD),
        RD_COMMERCE_ORDER_LINE_STOCK => Some(&READ_COMMERCE_ORDER_LINE_STOCK),
        RD_COMMERCE_ORDER_RESERVATIONS => Some(&READ_COMMERCE_ORDER_RESERVATIONS),
        RD_COMMERCE_LOT_AVAILABILITY => Some(&READ_COMMERCE_LOT_AVAILABILITY),
        RD_COMMERCE_QUALITY_HOLD_LINES => Some(&READ_COMMERCE_QUALITY_HOLD_LINES),
        RD_TRANSFER_OPTION_LOTS => Some(&READ_TRANSFER_OPTION_LOTS),
        RD_TRANSFER_DETAIL_LINES => Some(&READ_TRANSFER_DETAIL_LINES),
        RD_TRANSFER_DETAIL_ALLOCATIONS => Some(&READ_TRANSFER_DETAIL_ALLOCATIONS),
        RD_TRANSFER_DETAIL_DECISIONS => Some(&READ_TRANSFER_DETAIL_DECISIONS),
        RD_EXECUTIVE_AVAILABLE_STOCK_POINT => Some(&READ_EXECUTIVE_AVAILABLE_STOCK_POINT),
        RD_EXECUTIVE_INVENTORY_SHORTAGE_POINT => Some(&READ_EXECUTIVE_INVENTORY_SHORTAGE_POINT),
        RD_EXECUTIVE_STOCKED_LOCATION_POINT => Some(&READ_EXECUTIVE_STOCKED_LOCATION_POINT),
        RD_EXECUTIVE_INVENTORY_MOVEMENT_POINT => Some(&READ_EXECUTIVE_INVENTORY_MOVEMENT_POINT),
        RD_EXECUTIVE_AVAILABLE_STOCK_SEARCH => Some(&READ_RD_EXECUTIVE_AVAILABLE_STOCK_SEARCH),
        RD_EXECUTIVE_INVENTORY_SHORTAGE_SEARCH => {
            Some(&READ_RD_EXECUTIVE_INVENTORY_SHORTAGE_SEARCH)
        }
        RD_EXECUTIVE_STOCKED_LOCATION_SEARCH => Some(&READ_RD_EXECUTIVE_STOCKED_LOCATION_SEARCH),
        RD_EXECUTIVE_INVENTORY_MOVEMENT_SEARCH => {
            Some(&READ_RD_EXECUTIVE_INVENTORY_MOVEMENT_SEARCH)
        }
        RD_COMMERCE_RETURN_ALLOCATIONS_RETURNED => Some(&READ_COMMERCE_RETURN_ALLOCATIONS_RETURNED),
        RD_COMMERCE_RETURN_ALLOCATIONS_ORDER => Some(&READ_COMMERCE_RETURN_ALLOCATIONS_ORDER),
        RD_COMMERCE_RETURN_ALLOCATIONS_LINE => Some(&READ_COMMERCE_RETURN_ALLOCATIONS_LINE),
        RD_PRODUCTION_AVAILABLE_MATERIAL_LOTS => Some(&READ_PRODUCTION_AVAILABLE_MATERIAL_LOTS),
        RD_TRANSFER_ATTACHMENT_IMAGE => Some(&READ_TRANSFER_ATTACHMENT_IMAGE),
        RD_TRANSIT_ATTACHMENT_IMAGE => Some(&READ_TRANSIT_ATTACHMENT_IMAGE),
        RD_ATTACHMENT_IMAGE_STOCK_COUNT => Some(&READ_ATTACHMENT_IMAGE_STOCK_COUNT),
        RD_ATTACHMENT_IMAGE_LANDED_COST => Some(&READ_ATTACHMENT_IMAGE_LANDED_COST),
        RD_ATTACHMENT_IMAGE_LOT => Some(&READ_ATTACHMENT_IMAGE_LOT),
        RD_ATTACHMENT_IMAGE_TRANSIT => Some(&READ_ATTACHMENT_IMAGE_TRANSIT),
        RD_ATTACHMENT_IMAGE_TRANSFER => Some(&READ_ATTACHMENT_IMAGE_TRANSFER),
        RD_SCHEMA_READY_INITIAL => Some(&READ_SCHEMA_READY_INITIAL),
        RD_SCHEMA_READY_MANUFACTURING => Some(&READ_SCHEMA_READY_MANUFACTURING),
        RD_SCHEMA_READY_POS => Some(&READ_SCHEMA_READY_POS),
        RD_TRANSFER_PURCHASE_SOURCE => Some(&READ_TRANSFER_PURCHASE_SOURCE),
        RD_TRANSIT_PURCHASE_SOURCE => Some(&READ_TRANSIT_PURCHASE_SOURCE),
        RD_RECORD_EXISTS_TRANSFER => Some(&READ_RECORD_EXISTS_TRANSFER),
        RD_RECORD_EXISTS_TRANSIT => Some(&READ_RECORD_EXISTS_TRANSIT),
        RD_RECORD_EXISTS_LANDED_COST => Some(&READ_RECORD_EXISTS_LANDED_COST),
        RD_COMMERCE_LOT_RECORDS => Some(&READ_COMMERCE_LOT_RECORDS),
        RD_COMMERCE_STOCK_PAGE => Some(&READ_COMMERCE_STOCK_PAGE),
        RD_COMMERCE_MOVEMENTS_PAGE => Some(&READ_COMMERCE_MOVEMENTS_PAGE),
        RD_SUPPLY_PACKAGE_OBLIGATIONS => Some(&READ_RD_SUPPLY_PACKAGE_OBLIGATIONS),
        RD_SALES_PACKAGE_OBLIGATIONS_SALES => Some(&READ_RD_SALES_PACKAGE_OBLIGATIONS_SALES),
        RD_SALES_PACKAGE_OBLIGATIONS_ECOMMERCE => {
            Some(&READ_RD_SALES_PACKAGE_OBLIGATIONS_ECOMMERCE)
        }
        RD_PMS_PACKAGE_OBLIGATIONS => Some(&READ_RD_PMS_PACKAGE_OBLIGATIONS),
        RD_MANUFACTURING_PACKAGE_OBLIGATIONS => Some(&READ_RD_MANUFACTURING_PACKAGE_OBLIGATIONS),
        RD_EXECUTIVE_METRIC_INVENTORY => Some(&READ_RD_EXECUTIVE_METRIC_INVENTORY),
        RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_PRODUCT => {
            Some(&READ_RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_PRODUCT)
        }
        RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_WAREHOUSE => {
            Some(&READ_RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_WAREHOUSE)
        }
        RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_DEFAULT => {
            Some(&READ_RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_DEFAULT)
        }
        RD_EXECUTIVE_METRIC_SHORTAGES_PRODUCT => Some(&READ_RD_EXECUTIVE_METRIC_SHORTAGES_PRODUCT),
        RD_EXECUTIVE_METRIC_SHORTAGES_WAREHOUSE => {
            Some(&READ_RD_EXECUTIVE_METRIC_SHORTAGES_WAREHOUSE)
        }
        RD_EXECUTIVE_METRIC_SHORTAGES_DEFAULT => Some(&READ_RD_EXECUTIVE_METRIC_SHORTAGES_DEFAULT),
        RD_EXECUTIVE_METRIC_MOVEMENTS_MOVEMENT_TYPE => {
            Some(&READ_RD_EXECUTIVE_METRIC_MOVEMENTS_MOVEMENT_TYPE)
        }
        RD_EXECUTIVE_METRIC_MOVEMENTS_WAREHOUSE => {
            Some(&READ_RD_EXECUTIVE_METRIC_MOVEMENTS_WAREHOUSE)
        }
        RD_EXECUTIVE_METRIC_MOVEMENTS_UNIT => Some(&READ_RD_EXECUTIVE_METRIC_MOVEMENTS_UNIT),
        RD_EXECUTIVE_METRIC_MOVEMENTS_DEFAULT => Some(&READ_RD_EXECUTIVE_METRIC_MOVEMENTS_DEFAULT),
        RD_CALENDAR_TRANSIT_PLAIN => Some(&READ_RD_CALENDAR_TRANSIT_PLAIN),
        RD_CALENDAR_TRANSIT_ENFORCED => Some(&READ_RD_CALENDAR_TRANSIT_ENFORCED),
        RD_ATTACHMENT_CURRENT_PLAIN => Some(&READ_RD_ATTACHMENT_CURRENT_PLAIN),
        RD_ATTACHMENT_CURRENT_AUTHORITY => Some(&READ_RD_ATTACHMENT_CURRENT_AUTHORITY),
        RD_ATTACHMENT_CURRENT_HR => Some(&READ_RD_ATTACHMENT_CURRENT_HR),
        RD_ATTACHMENT_CURRENT_AUTHORITY_HR => Some(&READ_RD_ATTACHMENT_CURRENT_AUTHORITY_HR),
        _ => None,
    }
}

/// Owner-planned caller-unit attachment version steps retired from
/// `attachments-service-facts.ts`. The axum `command-plan` route resolves
/// these write kinds only from this registry (in addition to reads); the
/// caller executes the returned statement on its own open unit with the
/// same binds. The `inventory_lots` step carries no `updated_at` bind,
/// matching the retired literal.
pub const WR_ATTACHMENT_VERSION_COUNTS: &str = "inventory_write_attachment_version_counts";
const SQL_WR_ATTACHMENT_VERSION_COUNTS: &str =
    r#"UPDATE inventory_counts SET version=version+1,updated_at=? WHERE id=? AND version=?"#;
const WRITE_ATTACHMENT_VERSION_COUNTS: NativeStatement = NativeStatement {
    kind: WR_ATTACHMENT_VERSION_COUNTS,
    sql: SQL_WR_ATTACHMENT_VERSION_COUNTS,
    bind_count: 3,
    scope: "holding",
};
pub const WR_ATTACHMENT_VERSION_TRANSFERS: &str = "inventory_write_attachment_version_transfers";
const SQL_WR_ATTACHMENT_VERSION_TRANSFERS: &str =
    r#"UPDATE inventory_transfers SET version=version+1,updated_at=? WHERE id=? AND version=?"#;
const WRITE_ATTACHMENT_VERSION_TRANSFERS: NativeStatement = NativeStatement {
    kind: WR_ATTACHMENT_VERSION_TRANSFERS,
    sql: SQL_WR_ATTACHMENT_VERSION_TRANSFERS,
    bind_count: 3,
    scope: "holding",
};
pub const WR_ATTACHMENT_VERSION_TRANSIT: &str = "inventory_write_attachment_version_transit";
const SQL_WR_ATTACHMENT_VERSION_TRANSIT: &str =
    r#"UPDATE inventory_transit SET version=version+1,updated_at=? WHERE id=? AND version=?"#;
const WRITE_ATTACHMENT_VERSION_TRANSIT: NativeStatement = NativeStatement {
    kind: WR_ATTACHMENT_VERSION_TRANSIT,
    sql: SQL_WR_ATTACHMENT_VERSION_TRANSIT,
    bind_count: 3,
    scope: "holding",
};
pub const WR_ATTACHMENT_VERSION_LOTS: &str = "inventory_write_attachment_version_lots";
const SQL_WR_ATTACHMENT_VERSION_LOTS: &str =
    r#"UPDATE inventory_lots SET version=version+1 WHERE id=? AND version=?"#;
const WRITE_ATTACHMENT_VERSION_LOTS: NativeStatement = NativeStatement {
    kind: WR_ATTACHMENT_VERSION_LOTS,
    sql: SQL_WR_ATTACHMENT_VERSION_LOTS,
    bind_count: 2,
    scope: "holding",
};
pub const WR_ATTACHMENT_VERSION_LANDED_COSTS: &str =
    "inventory_write_attachment_version_landed_costs";
const SQL_WR_ATTACHMENT_VERSION_LANDED_COSTS: &str =
    r#"UPDATE inventory_landed_costs SET version=version+1,updated_at=? WHERE id=? AND version=?"#;
const WRITE_ATTACHMENT_VERSION_LANDED_COSTS: NativeStatement = NativeStatement {
    kind: WR_ATTACHMENT_VERSION_LANDED_COSTS,
    sql: SQL_WR_ATTACHMENT_VERSION_LANDED_COSTS,
    bind_count: 3,
    scope: "holding",
};

const WRITES: &[NativeStatement] = &[
    WRITE_ATTACHMENT_VERSION_COUNTS,
    WRITE_ATTACHMENT_VERSION_TRANSFERS,
    WRITE_ATTACHMENT_VERSION_TRANSIT,
    WRITE_ATTACHMENT_VERSION_LOTS,
    WRITE_ATTACHMENT_VERSION_LANDED_COSTS,
];

const PLAN_WRITE_KINDS: &[&str] = &[
    "inventory_stmt_1",
    "inventory_stmt_2",
    "inventory_stmt_3",
    "inventory_stmt_4",
    "inventory_stmt_5",
    "inventory_stmt_6",
    "inventory_stmt_7",
    "inventory_stmt_8",
    "inventory_stmt_9",
    "inventory_stmt_10",
    "inventory_stmt_11",
    "inventory_stmt_12",
    "inventory_stmt_13",
    "inventory_stmt_14",
    "inventory_stmt_15",
];

/// Resolve an allow-listed owner write kind. Write kinds are never reads.
pub fn write_statement(kind: &str) -> Option<&'static NativeStatement> {
    WRITES
        .iter()
        .find(|statement| statement.kind == kind)
        .or_else(|| {
            PLAN_WRITE_KINDS
                .contains(&kind)
                .then(|| STATEMENTS.iter().find(|statement| statement.kind == kind))
                .flatten()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_statement_is_well_formed() {
        for s in STATEMENTS {
            assert!(
                s.sql.trim_start().starts_with("INSERT")
                    || s.sql.trim_start().starts_with("UPDATE")
                    || s.sql.trim_start().starts_with("DELETE")
            );
            let max = s
                .sql
                .split('$')
                .skip(1)
                .filter_map(|x| {
                    x.chars()
                        .take_while(|c| c.is_ascii_digit())
                        .collect::<String>()
                        .parse::<usize>()
                        .ok()
                })
                .max()
                .unwrap_or(0);
            assert_eq!(max, s.bind_count, "{}", s.kind);
        }
    }

    #[test]
    fn covers_every_distinct_retired_statement() {
        assert_eq!(STATEMENTS.len(), 15);
    }

    #[test]
    fn read_plan_is_call_unit_and_ledger_free() {
        for kind in [
            RD_POS_STARTUP_INVENTORY_STATE,
            RD_WORKFLOW_DOCUMENT_STOCK_COUNT,
            RD_WORKFLOW_DOCUMENT_TRANSFER,
            RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT,
            RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER,
            RD_LEDGER_SUPPLEMENT_ROWS,
            RD_LOT_BALANCE_SUPPLEMENT_ROWS,
            RD_LEDGER_SUPPLEMENT_ROW,
            RD_LOT_SUPPLEMENT_ROW,
            RD_STOCK_SUPPLEMENT_ROW,
            RD_STOCK_COUNT_ROW,
            RD_COUNT_SOURCE_ROW,
            RD_SERVICE_INITIAL_COUNT_ROW,
            RD_COUNT_STATUS,
            RD_SERVICE_COUNT_PERSISTED,
            RD_PURCHASE_REPLAY,
            RD_COMMAND_REPLAY,
            RD_LOT_BALANCE_VERSION,
            RD_TRANSFER_STATUS,
            RD_STOCK_COUNT_DELTAS,
            RD_ACTIVE_RESERVATIONS_TOTAL,
            RD_LEDGER_MOVEMENT_AFTER,
            RD_ATTACHMENT_OPERATIONAL_TRANSFER,
            RD_TRANSIT_ATTACHMENT_DESCRIPTOR,
            RD_ATTACHMENT_DESCRIPTOR_LANDED_COST,
            RD_ATTACHMENT_DESCRIPTOR_STOCK_COUNT,
            RD_ATTACHMENT_DESCRIPTOR_TRANSFER,
            RD_ATTACHMENT_DESCRIPTOR_TRANSIT,
            RD_ATTACHMENT_DESCRIPTOR_LOT,
            RD_COMMERCE_ATTACHMENT_STOCK_IMAGE,
            RD_IN_TRANSIT_CURRENCY_TOTALS,
            RD_FULFILLMENT_LOT_ALLOCATION,
            RD_ORDER_RESERVATIONS_BY_LINE,
            RD_LOT_BALANCE_BY_LOT_WAREHOUSE,
            RD_TRANSIT_EVENTS_WITH_RESOLUTION,
            RD_POSTED_TRANSIT_TRANSFER,
            RD_TRANSFER_BY_ID,
            RD_TRANSIT_DISPATCH_LINES,
            RD_LANDED_COST_DETAIL_LINES,
            RD_LANDED_COST_DETAIL_LOTS,
            RD_LANDED_COST_DETAIL_EVENTS,
            RD_TRANSIT_DETAIL_LOTS,
            RD_SELECTABLE_TRANSIT_LOTS,
            RD_COUNT_ATTACHMENT_IMAGE,
            RD_COUNT_ATTACHMENT_QUALITY_IMAGE,
            RD_ATTACHMENT_QUALITY_IMAGE,
            RD_ATTACHMENT_LOT_IMAGE,
            RD_ATTACHMENT_MANUFACTURING_COUNT_IMAGE,
            RD_STOCK_HISTORY_EXISTS,
            RD_COUNT_RECORD_EXISTS,
            RD_COUNT_MARKED_EXISTS,
            RD_INITIAL_COUNT_SOURCE_PROOF,
            RD_POS_COUNT_SOURCE_PROOF,
            RD_MANUFACTURING_COUNT_SOURCE_IMAGE,
            RD_MANUFACTURING_COUNT_SOURCE_PROOF,
            INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT,
            INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT,
            INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT,
            INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT,
            INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE,
            INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE,
            INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE,
            INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE,
            INVENTORY_RD_COUNT_HISTORY_LIST_CONTEXTLESS,
            INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT,
            INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT,
            INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE,
            INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE,
            INVENTORY_RD_COUNT_INITIAL_DESTINATIONS,
            INVENTORY_RD_TRANSIT_SCOPED,
            INVENTORY_RD_TRANSIT_LIST,
            INVENTORY_RD_TRANSIT_LINES,
            INVENTORY_RD_LANDED_ATTACHMENT_IMAGE,
            INVENTORY_RD_LANDED_SOURCE,
            INVENTORY_RD_QUALITY_COUNT_SOURCE,
            INVENTORY_RD_QUALITY_PRODUCT_ENTRY,
            INVENTORY_RD_POS_COUNT_SOURCE_IMAGE,
            INVENTORY_RD_INITIAL_ENTRY_INITIAL_HISTORY,
            INVENTORY_RD_INITIAL_ENTRY_INITIAL_NEW,
            INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_HISTORY,
            INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_NEW,
            INVENTORY_RD_INITIAL_ENTRY_POS_HISTORY,
            INVENTORY_RD_INITIAL_ENTRY_POS_NEW,
            INVENTORY_RD_INITIAL_ENTRY_SERVICE_HISTORY,
            INVENTORY_RD_INITIAL_ENTRY_SERVICE_NEW,
            INVENTORY_RD_COUNT_SCOPE_ALLOWED,
            INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED,
            INVENTORY_RD_TRANSFER_SCOPE_ALLOWED,
            RD_SERVICE_COUNT_SOURCE_PROOF,
            RD_SERVICE_COUNT_SOURCE_IMAGE,
            RD_COUNT_SCOPED,
            RD_COUNT_LINES,
            RD_COUNT_DECISIONS,
            RD_COMMERCE_STOCK_RESERVATIONS,
            RD_COMMERCE_LEDGER_HEAD,
            RD_COMMERCE_ORDER_LINE_STOCK,
            RD_COMMERCE_ORDER_RESERVATIONS,
            RD_COMMERCE_LOT_AVAILABILITY,
            RD_COMMERCE_QUALITY_HOLD_LINES,
            RD_TRANSFER_OPTION_LOTS,
            RD_TRANSFER_DETAIL_LINES,
            RD_TRANSFER_DETAIL_ALLOCATIONS,
            RD_TRANSFER_DETAIL_DECISIONS,
            RD_EXECUTIVE_AVAILABLE_STOCK_POINT,
            RD_EXECUTIVE_INVENTORY_SHORTAGE_POINT,
            RD_EXECUTIVE_STOCKED_LOCATION_POINT,
            RD_EXECUTIVE_INVENTORY_MOVEMENT_POINT,
            RD_COMMERCE_RETURN_ALLOCATIONS_RETURNED,
            RD_COMMERCE_RETURN_ALLOCATIONS_ORDER,
            RD_COMMERCE_RETURN_ALLOCATIONS_LINE,
            RD_PRODUCTION_AVAILABLE_MATERIAL_LOTS,
            RD_TRANSFER_ATTACHMENT_IMAGE,
            RD_TRANSIT_ATTACHMENT_IMAGE,
            RD_ATTACHMENT_IMAGE_STOCK_COUNT,
            RD_ATTACHMENT_IMAGE_LANDED_COST,
            RD_ATTACHMENT_IMAGE_LOT,
            RD_ATTACHMENT_IMAGE_TRANSIT,
            RD_ATTACHMENT_IMAGE_TRANSFER,
            RD_SCHEMA_READY_INITIAL,
            RD_SCHEMA_READY_MANUFACTURING,
            RD_SCHEMA_READY_POS,
            RD_TRANSFER_PURCHASE_SOURCE,
            RD_TRANSIT_PURCHASE_SOURCE,
            RD_RECORD_EXISTS_TRANSFER,
            RD_RECORD_EXISTS_TRANSIT,
            RD_RECORD_EXISTS_LANDED_COST,
            RD_COMMERCE_LOT_RECORDS,
            RD_COMMERCE_STOCK_PAGE,
            RD_COMMERCE_MOVEMENTS_PAGE,
        ] {
            assert!(is_read(kind));
            let read = read_statement(kind).expect("read kind");
            let trimmed = read.sql.trim_start();
            assert!(
                trimmed.starts_with("SELECT") || trimmed.starts_with("WITH"),
                "{kind}"
            );
            assert_eq!(read.sql.matches('?').count(), read.bind_count, "{kind}");
            assert_eq!(read.scope, "holding", "{kind}");
        }
        assert!(!is_read("inventory_stmt_1"));
        let read = read_statement(RD_LEDGER_SUPPLEMENT_ROWS).expect("read kind");
        assert_eq!(read.bind_count, 3);
        assert!(read_statement("inventory_stmt_1").is_none());
    }

    /// Parity witness for the single-row `records-record-details-owned-facts`
    /// reads: each native plan is the resolved retired owner literal with the
    /// commerce/finance projections inlined and the caller's unit binds intact.
    #[test]
    fn single_row_read_plans_match_retired_owner_statements() {
        let ledger = read_statement(RD_LEDGER_SUPPLEMENT_ROW).expect("read kind");
        assert_eq!(ledger.bind_count, 4);
        assert!(ledger.sql.contains("FROM inventory_ledger m"));
        assert!(ledger.sql.contains("JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p"));
        assert!(ledger.sql.contains("LEFT JOIN (SELECT \"id\",\"company_id\",\"name\",\"base_currency\",\"accounting_basis\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM finance_charts) c"));
        assert!(
            ledger.sql.ends_with(
                "WHERE m.id=? AND w.company_id=? AND (?::text IS NULL OR w.branch_id=?)"
            )
        );

        let lot = read_statement(RD_LOT_SUPPLEMENT_ROW).expect("read kind");
        assert_eq!(lot.bind_count, 5);
        assert!(
            lot.sql
                .starts_with("SELECT l.*,p.sku,p.name,p.unit FROM inventory_lots l")
        );
        assert!(lot.sql.contains("EXISTS(SELECT 1 FROM inventory_lot_balances b JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=b.warehouse_id WHERE b.lot_id=l.id AND w.company_id=? AND (?::text IS NULL OR w.branch_id=?))"));

        let stock = read_statement(RD_STOCK_SUPPLEMENT_ROW).expect("read kind");
        assert_eq!(stock.bind_count, 5);
        assert!(stock.sql.contains("COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0) reserved_milli"));
        assert!(stock.sql.contains(
            "inventory_quarantined_quantity(s.warehouse_id,s.product_id) quarantined_milli"
        ));
        assert!(stock.sql.ends_with("WHERE s.product_id=? AND s.warehouse_id=? AND w.company_id=? AND (?::text IS NULL OR w.branch_id=?)"));
    }

    /// Parity witness for the `document-posting-preview-facts` read family: the
    /// single-row stock-count plan and the delta array plan are the exact
    /// statements the retired TypeScript literals bound, with caller-unit binds.
    #[test]
    fn document_posting_preview_read_plans_match_retired_owner_statements() {
        let count = read_statement(RD_STOCK_COUNT_ROW).expect("read kind");
        assert_eq!(count.bind_count, 2);
        assert_eq!(
            count.sql,
            "SELECT * FROM inventory_counts WHERE company_id=? AND id=?"
        );

        let deltas = read_statement(RD_STOCK_COUNT_DELTAS).expect("read kind");
        assert_eq!(deltas.bind_count, 1);
        assert_eq!(
            deltas.sql,
            "SELECT counted_value_minor-snapshot_value_minor delta FROM inventory_count_lines WHERE count_id=?"
        );
    }

    /// Parity witness for the `count-purchases` source point read: the native
    /// plan is the exact statement the retired TypeScript literal bound, with
    /// four caller-unit scope binds and no cross-owner projection.
    #[test]
    fn count_purchase_source_read_plan_matches_retired_owner_statement() {
        let source = read_statement(RD_COUNT_SOURCE_ROW).expect("read kind");
        assert!(is_read(RD_COUNT_SOURCE_ROW));
        assert_eq!(source.bind_count, 4);
        assert_eq!(
            source.sql,
            "SELECT id,company_id,branch_id,warehouse_id FROM inventory_counts WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)"
        );
    }

    /// Parity witness for the service physical-count source probe: the native
    /// plan is the exact statement the retired TypeScript literal bound, with
    /// two caller-unit scope binds and no cross-owner projection.
    #[test]
    fn service_initial_count_source_read_plan_matches_retired_owner_statement() {
        let source = read_statement(RD_SERVICE_INITIAL_COUNT_ROW).expect("read kind");
        assert!(is_read(RD_SERVICE_INITIAL_COUNT_ROW));
        assert_eq!(source.bind_count, 2);
        assert_eq!(
            source.sql,
            "SELECT 1 FROM inventory_service_initial_physical_sources WHERE count_id=? AND company_id=?"
        );
    }

    /// Parity witness for the canonical count-status point read shared by the
    /// four count-source flows: byte-identical statement, two caller-unit binds.
    #[test]
    fn count_status_read_plan_matches_retired_owner_statement() {
        let status = read_statement(RD_COUNT_STATUS).expect("read kind");
        assert!(is_read(RD_COUNT_STATUS));
        assert_eq!(status.bind_count, 2);
        assert_eq!(
            status.sql,
            "SELECT status FROM inventory_counts WHERE id=? AND company_id=?"
        );
    }

    /// Parity witness for the service-count persisted marker: the native plan
    /// is the exact read-only statement the TypeScript literal bound, with the
    /// same two binds executed on the caller's already-open Holding unit.
    #[test]
    fn service_count_persisted_marker_read_plan_matches_retired_owner_statement() {
        let marker = read_statement(RD_SERVICE_COUNT_PERSISTED).expect("read kind");
        assert!(is_read(RD_SERVICE_COUNT_PERSISTED));
        assert_eq!(marker.bind_count, 2);
        assert_eq!(
            marker.sql,
            "SELECT EXISTS(SELECT 1 FROM command_receipts r WHERE r.operation='inventory.count.create' AND r.record_id=? AND (r.result_json IS NULL OR jsonb_typeof(r.result_json::jsonb)<>'object' OR jsonb_exists(r.result_json::jsonb,'_serviceInitialPhysicalStockCount'))) OR EXISTS(SELECT 1 FROM inventory_service_initial_physical_sources WHERE count_id=?) AS marked"
        );
    }

    /// Parity witness for the canonical replay probes: both native plans are
    /// byte-identical to the TypeScript literals, with row presence deciding
    /// replay on the caller's already-open Holding unit.
    #[test]
    fn replay_probe_read_plans_match_retired_owner_statements() {
        let purchase = read_statement(RD_PURCHASE_REPLAY).expect("read kind");
        let command = read_statement(RD_COMMAND_REPLAY).expect("read kind");
        assert!(is_read(RD_PURCHASE_REPLAY) && is_read(RD_COMMAND_REPLAY));
        assert_eq!(purchase.bind_count, 5);
        assert_eq!(command.bind_count, 4);
        assert_eq!(
            purchase.sql,
            "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"
        );
        assert_eq!(
            command.sql,
            "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"
        );
    }

    /// Parity witness for the two retired r33 scoped-field probes: the native
    /// plans are byte-identical to the pre-dedupe literals with the same two
    /// binds and no lock clause.
    #[test]
    fn scoped_field_read_plans_match_retired_owner_statements() {
        let lot = read_statement(RD_LOT_BALANCE_VERSION).expect("read kind");
        let transfer = read_statement(RD_TRANSFER_STATUS).expect("read kind");
        assert!(is_read(RD_LOT_BALANCE_VERSION) && is_read(RD_TRANSFER_STATUS));
        assert_eq!(lot.bind_count, 2);
        assert_eq!(transfer.bind_count, 2);
        assert_eq!(
            lot.sql,
            "SELECT version FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=?"
        );
        assert_eq!(
            transfer.sql,
            "SELECT status FROM inventory_transfers WHERE id=? AND company_id=?"
        );
    }

    /// Parity witness for the owner-local `pos-core-facts` read family: each
    /// native plan is the exact statement the retired TypeScript literals bound,
    /// with caller-unit binds and no cross-owner projection.
    #[test]
    fn pos_core_facts_read_plans_match_retired_owner_statements() {
        let total = read_statement(RD_ACTIVE_RESERVATIONS_TOTAL).expect("read kind");
        assert_eq!(
            total.sql,
            "SELECT COALESCE(SUM(quantity_milli),0) n FROM inventory_active_reservations WHERE warehouse_id=? AND product_id=?"
        );
        assert_eq!(total.bind_count, 2);

        let movement = read_statement(RD_LEDGER_MOVEMENT_AFTER).expect("read kind");
        assert_eq!(
            movement.sql,
            "SELECT id FROM inventory_ledger WHERE warehouse_id=? AND product_id=? AND movement_date>? LIMIT 1"
        );
        assert_eq!(movement.bind_count, 3);
    }

    /// Parity witness for the owner-local `pos-startup-sources` posting-state
    /// read: the native plan is the exact statement the retired TypeScript
    /// literal bound on Inventory's `inventory_counts` table, with the caller's
    /// two company binds intact and no cross-owner projection.
    #[test]
    fn pos_startup_inventory_state_read_plan_matches_retired_owner_statement() {
        let read = read_statement(RD_POS_STARTUP_INVENTORY_STATE).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT EXISTS(SELECT 1 FROM inventory_counts WHERE company_id=? AND status='posted') economics,COALESCE((SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM inventory_counts c WHERE c.company_id=?),'[]'::jsonb)::text image"
        );
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), read.bind_count);
        assert_eq!(read.scope, "holding");
        assert!(!read.sql.contains("commerce_"));
    }

    /// Parity witness for the owner-local `workflow-document-sources` read
    /// family: each native plan is the exact statement the retired TypeScript
    /// adapter bound on Inventory's own counts/transfers tables, with the
    /// caller-unit binds intact and no cross-owner projection.
    #[test]
    fn workflow_document_read_plans_match_retired_owner_statements() {
        let cases = [
            (
                RD_WORKFLOW_DOCUMENT_STOCK_COUNT,
                "SELECT * FROM inventory_counts WHERE company_id=? AND id=?",
            ),
            (
                RD_WORKFLOW_DOCUMENT_TRANSFER,
                "SELECT * FROM inventory_transfers WHERE company_id=? AND id=?",
            ),
            (
                RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT,
                "SELECT * FROM inventory_counts WHERE company_id=? AND id>? ORDER BY id LIMIT 100",
            ),
            (
                RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER,
                "SELECT * FROM inventory_transfers WHERE company_id=? AND id>? ORDER BY id LIMIT 100",
            ),
        ];
        for (kind, expected) in cases {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, expected, "{kind}");
            assert_eq!(read.bind_count, 2, "{kind}");
            assert_eq!(read.sql.matches('?').count(), read.bind_count, "{kind}");
            assert_eq!(read.scope, "holding", "{kind}");
            assert!(!read.sql.contains("commerce_"), "{kind}");
        }
    }

    /// Parity witness for the owner-local `attachments-operational-facts` read:
    /// the native plan is the exact statement the retired TypeScript literal
    /// bound on the inventory owner's `inventory_transfers` table, with the
    /// caller-unit binds intact and no cross-owner projection.
    #[test]
    fn attachment_operational_transfer_read_plan_matches_retired_owner_statement() {
        let transfer = read_statement(RD_ATTACHMENT_OPERATIONAL_TRANSFER).expect("read kind");
        assert_eq!(
            transfer.sql,
            "SELECT company_id,source_branch_id,target_branch_id,NULL::text department_id,version,status,created_by,prepared_by,delivery_mode FROM inventory_transfers WHERE id=? AND company_id=?"
        );
        assert_eq!(transfer.bind_count, 2);
        assert!(transfer.sql.trim_start().starts_with("SELECT"));
        assert_eq!(transfer.sql.matches('?').count(), transfer.bind_count);
    }

    /// Parity witness for the owner-local `attachments-policy-facts` transit
    /// descriptor read: the native plan is the exact statement the retired
    /// TypeScript literal bound on the inventory owner's `inventory_transit`
    /// table, with the caller-unit binds intact and no cross-owner projection.
    #[test]
    fn transit_attachment_descriptor_read_plan_matches_retired_owner_statement() {
        let transit = read_statement(RD_TRANSIT_ATTACHMENT_DESCRIPTOR).expect("read kind");
        assert_eq!(
            transit.sql,
            "SELECT company_id,source_branch_id,target_branch_id,version FROM inventory_transit WHERE id=? AND company_id=?"
        );
        assert_eq!(transit.bind_count, 2);
        assert!(transit.sql.trim_start().starts_with("SELECT"));
        assert_eq!(transit.sql.matches('?').count(), transit.bind_count);
    }

    /// Parity witness for the `attachments-policy-facts` descriptor family:
    /// each fixed plan is exactly the statement the retired TypeScript template
    /// resolved for that target type (constant branch/version columns, NULL
    /// department and empty extra), with the caller-unit binds intact.
    #[test]
    fn attachment_descriptor_read_plans_match_retired_owner_statements() {
        let cases = [
            (
                RD_ATTACHMENT_DESCRIPTOR_LANDED_COST,
                "SELECT company_id,branch_id AS branch_id,NULL AS department_id,version AS version FROM inventory_landed_costs WHERE id=? AND company_id=?",
            ),
            (
                RD_ATTACHMENT_DESCRIPTOR_STOCK_COUNT,
                "SELECT company_id,branch_id AS branch_id,NULL AS department_id,version AS version FROM inventory_counts WHERE id=? AND company_id=?",
            ),
            (
                RD_ATTACHMENT_DESCRIPTOR_TRANSFER,
                "SELECT company_id,source_branch_id AS branch_id,NULL AS department_id,version AS version FROM inventory_transfers WHERE id=? AND company_id=?",
            ),
            (
                RD_ATTACHMENT_DESCRIPTOR_TRANSIT,
                "SELECT company_id,source_branch_id AS branch_id,NULL AS department_id,version AS version FROM inventory_transit WHERE id=? AND company_id=?",
            ),
            (
                RD_ATTACHMENT_DESCRIPTOR_LOT,
                "SELECT company_id,NULL AS branch_id,NULL AS department_id,version AS version FROM inventory_lots WHERE id=? AND company_id=?",
            ),
        ];
        for (kind, expected) in cases {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, expected, "{kind}");
            assert_eq!(read.bind_count, 2, "{kind}");
            assert_eq!(read.sql.matches('?').count(), read.bind_count, "{kind}");
            assert_eq!(read.scope, "holding", "{kind}");
        }
    }

    /// Parity witness for the owner-local `commerce-attachment-sources` stock
    /// image: the native plan aggregates only Inventory's own reservation,
    /// allocation, lot and lot-balance tables with the retired literal's four
    /// caller-unit binds and `image` column alias.
    #[test]
    fn commerce_attachment_stock_image_plan_matches_retired_owner_statement() {
        let read = read_statement(RD_COMMERCE_ATTACHMENT_STOCK_IMAGE).expect("read kind");
        assert_eq!(read.bind_count, 4);
        assert_eq!(read.sql.matches('?').count(), read.bind_count);
        assert_eq!(read.scope, "holding");
        assert!(read.sql.starts_with("WITH allocations AS MATERIALIZED(SELECT a.* FROM inventory_fulfillment_lot_allocations a"));
        assert!(read.sql.contains("lots AS MATERIALIZED(SELECT l.* FROM inventory_lots l WHERE l.company_id=? AND(l.id IN(SELECT lot_id FROM allocations)"));
        assert!(read.sql.contains("FROM inventory_order_reservations r WHERE r.order_line_id IN(SELECT jsonb_array_elements_text(?::jsonb))"));
        assert!(
            read.sql.contains(
                "FROM inventory_lot_balances b JOIN lots l ON l.id=b.lot_id))::text image"
            )
        );
        assert!(!read.sql.contains("commerce_"));
    }

    /// Parity witness for the owner-local `commerce-facts` in-transit totals
    /// read: the native plan is the exact statement the retired TypeScript
    /// literal bound on Inventory's `inventory_in_transit` table, with the same
    /// four caller-unit binds and full array result shape.
    #[test]
    fn in_transit_currency_totals_plan_matches_retired_owner_statement() {
        let read = read_statement(RD_IN_TRANSIT_CURRENCY_TOTALS).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT currency,count(*) line_count,SUM(value_minor) value_minor FROM inventory_in_transit WHERE company_id=? AND quantity_milli>0 AND (?::text IS NULL OR source_branch_id=? OR target_branch_id=?) GROUP BY currency ORDER BY currency"
        );
        assert_eq!(read.bind_count, 4);
        assert_eq!(read.sql.matches('?').count(), read.bind_count);
        assert_eq!(read.scope, "holding");
    }

    /// Parity witness for the owner-local `commerce-facts` fulfillment lot
    /// allocation read: the native plan is the exact statement the retired
    /// TypeScript literal bound on Inventory's own allocation and lot tables,
    /// with the caller-unit binds intact and no cross-owner projection.
    #[test]
    fn fulfillment_lot_allocation_plan_matches_retired_owner_statement() {
        let read = read_statement(RD_FULFILLMENT_LOT_ALLOCATION).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT a.*,l.tracking_mode FROM inventory_fulfillment_lot_allocations a JOIN inventory_lots l ON l.id=a.lot_id WHERE a.fulfillment_line_id=? AND a.lot_id=?"
        );
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), read.bind_count);
        assert_eq!(read.scope, "holding");
    }

    /// Parity witness: the native plan for the lot-balance supplement is the
    /// exact statement the retired TypeScript `readRecordSupplementDataRows`
    /// bound (with the commerce warehouse projection inlined). The owner owns
    /// this SQL, so the TS adapter emits none of it.
    #[test]
    fn lot_balance_read_plan_matches_retired_owner_statement() {
        let read = read_statement(RD_LOT_BALANCE_SUPPLEMENT_ROWS).expect("read kind");
        assert_eq!(read.bind_count, 5);
        assert_eq!(read.sql.matches('?').count(), read.bind_count);
        assert_eq!(
            read.sql,
            r#"SELECT b.*,w.name warehouse_name FROM inventory_lot_balances b JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=b.warehouse_id WHERE b.lot_id=? AND w.company_id=? AND (?::text IS NULL OR w.branch_id=?) ORDER BY w.name LIMIT 31 OFFSET ?"#
        );
    }

    /// Parity witness for the owner-local `commerce-facts` order-reservation
    /// and lot-balance reads: each native plan is the exact statement the
    /// retired TypeScript literals bound on Inventory's own tables, with the
    /// caller-unit binds intact and the same `.all()`/`.first()` result shape.
    #[test]
    fn commerce_facts_order_reservation_and_lot_balance_reads_match_retired_owner_statements() {
        let reservations = read_statement(RD_ORDER_RESERVATIONS_BY_LINE).expect("read kind");
        assert_eq!(
            reservations.sql,
            "SELECT * FROM inventory_order_reservations WHERE order_line_id=? AND quantity_milli>consumed_milli+released_milli AND expires_at>floor(extract(epoch FROM statement_timestamp())*1000)::bigint ORDER BY created_at,id"
        );
        assert_eq!(reservations.bind_count, 1);
        assert_eq!(
            reservations.sql.matches('?').count(),
            reservations.bind_count
        );
        assert_eq!(reservations.scope, "holding");

        let balance = read_statement(RD_LOT_BALANCE_BY_LOT_WAREHOUSE).expect("read kind");
        assert_eq!(
            balance.sql,
            "SELECT * FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=?"
        );
        assert_eq!(balance.bind_count, 2);
        assert_eq!(balance.sql.matches('?').count(), balance.bind_count);
        assert_eq!(balance.scope, "holding");
    }

    /// Parity witness for the `inventory-transit` fixed reads: each native plan
    /// is the exact statement the retired TypeScript adapter bound on the
    /// inventory owner's own tables, with the caller-unit binds intact and the
    /// same `.all()`/`.first()` result shape.
    #[test]
    fn inventory_transit_fixed_reads_match_retired_owner_statements() {
        let cases = [
            (
                RD_TRANSIT_EVENTS_WITH_RESOLUTION,
                "SELECT e.*,(SELECT r.kind FROM inventory_transit_events r WHERE r.proposal_id=e.id) resolution FROM inventory_transit_events e WHERE e.transit_id=? ORDER BY e.created_at,e.id",
                1,
            ),
            (
                RD_POSTED_TRANSIT_TRANSFER,
                "SELECT id,version FROM inventory_transfers WHERE id=? AND company_id=? AND status='posted' AND delivery_mode='transit'",
                2,
            ),
            (
                RD_TRANSFER_BY_ID,
                "SELECT * FROM inventory_transfers WHERE id=?",
                1,
            ),
            (
                RD_TRANSIT_DISPATCH_LINES,
                "SELECT l.*,s.source_version,s.source_quantity_milli,s.source_value_minor,s.product_version FROM inventory_transit_lines l JOIN inventory_transfer_lines s ON s.id=l.source_line_id WHERE l.transit_id=? ORDER BY l.id",
                1,
            ),
        ];
        for (kind, expected, binds) in cases {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, expected, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), read.bind_count, "{kind}");
            assert_eq!(read.scope, "holding", "{kind}");
        }
    }

    /// Parity witness for the `inventory-landed-costs` detail child reads:
    /// each native plan is the exact statement the retired TypeScript adapter
    /// bound on the inventory owner's own tables, with the caller-unit bind
    /// intact and the same `.all()` result shape.
    #[test]
    fn landed_cost_detail_read_plans_match_retired_owner_statements() {
        let cases = [
            (
                RD_LANDED_COST_DETAIL_LINES,
                "SELECT l.*,p.sku,p.name,p.unit,p.tracking_mode FROM inventory_landed_cost_lines l JOIN commerce_products p ON p.id=l.product_id WHERE l.landed_cost_id=? ORDER BY l.ordinal",
            ),
            (
                RD_LANDED_COST_DETAIL_LOTS,
                "SELECT x.*,l.lot_code,l.serial_number FROM inventory_landed_cost_lots x JOIN inventory_lots l ON l.id=x.lot_id JOIN inventory_landed_cost_lines line ON line.id=x.landed_cost_line_id WHERE line.landed_cost_id=? ORDER BY line.ordinal,x.id",
            ),
            (
                RD_LANDED_COST_DETAIL_EVENTS,
                "SELECT * FROM inventory_landed_cost_events WHERE landed_cost_id=? ORDER BY created_at,id",
            ),
        ];
        for (kind, expected) in cases {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, expected, "{kind}");
            assert_eq!(read.bind_count, 1, "{kind}");
            assert_eq!(read.sql.matches('?').count(), read.bind_count, "{kind}");
            assert_eq!(read.scope, "holding", "{kind}");
            assert!(is_read(kind), "{kind}");
        }
    }

    /// Parity witness for the `inventory-transit` detail-lot child reads: each
    /// native plan is the exact statement the retired TypeScript adapter bound,
    /// with the resolved pending-loss SUM, caller-unit bind and `.all()` shape.
    #[test]
    fn transit_detail_lot_read_plans_match_retired_owner_statements() {
        let pending_loss = "COALESCE((SELECT SUM(le.quantity_milli) FROM inventory_transit_lot_events le JOIN inventory_transit_events e ON e.id=le.event_id WHERE le.transit_lot_id=tl.id AND e.kind='loss_requested' AND NOT EXISTS(SELECT 1 FROM inventory_transit_events r WHERE r.proposal_id=e.id)),0)";
        let cases = [
            (
                RD_TRANSIT_DETAIL_LOTS,
                format!(
                    "SELECT tl.*,l.lot_code,l.serial_number,l.expiry_date,{pending_loss} pending_loss_milli FROM inventory_transit_lots tl JOIN inventory_lots l ON l.id=tl.lot_id JOIN inventory_transit_lines line ON line.id=tl.transit_line_id WHERE line.transit_id=? ORDER BY line.id,l.expiry_date NULLS LAST,l.id"
                ),
            ),
            (
                RD_SELECTABLE_TRANSIT_LOTS,
                format!(
                    "SELECT tl.*,{pending_loss} pending_loss_milli FROM inventory_transit_lots tl WHERE tl.transit_line_id=? ORDER BY tl.id"
                ),
            ),
        ];
        for (kind, expected) in cases {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, expected, "{kind}");
            assert_eq!(read.bind_count, 1, "{kind}");
            assert_eq!(read.sql.matches('?').count(), read.bind_count, "{kind}");
            assert_eq!(read.scope, "holding", "{kind}");
            assert!(is_read(kind), "{kind}");
        }
    }

    /// Parity witness for the count-attachment and attachment-source point
    /// reads: each native plan is the exact statement the retired TypeScript
    /// adapters bound, with the caller-unit binds intact and the same row shape.
    #[test]
    fn count_attachment_point_read_plans_match_retired_owner_statements() {
        let image = read_statement(RD_COUNT_ATTACHMENT_IMAGE).expect("read kind");
        assert_eq!(image.bind_count, 2);
        assert!(
            image
                .sql
                .starts_with("SELECT jsonb_build_object('count',to_jsonb(count_file_source)")
        );
        assert!(
            image
                .sql
                .ends_with("FROM inventory_counts count_file_source WHERE id=? AND company_id=?")
        );
        let quality = read_statement(RD_COUNT_ATTACHMENT_QUALITY_IMAGE).expect("read kind");
        assert_eq!(quality.bind_count, 2);
        assert!(
            quality
                .sql
                .starts_with("SELECT to_jsonb(disposal)::text image FROM (")
        );
        assert!(
            quality
                .sql
                .ends_with("WHERE id=? AND company_id=? AND kind='customer-return'")
        );
        assert_eq!(
            quality.sql,
            count_attachment_quality_image_sql!(),
            "guard and read share one projection"
        );
        let lots = read_statement(RD_ATTACHMENT_LOT_IMAGE).expect("read kind");
        assert_eq!(lots.bind_count, 2);
        assert_eq!(
            lots.sql,
            "SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id)::text image FROM inventory_lots lot WHERE lot.company_id=? AND lot.id IN (SELECT jsonb_array_elements_text(?::jsonb))"
        );
        let attachment_quality = read_statement(RD_ATTACHMENT_QUALITY_IMAGE).expect("read kind");
        assert_eq!(attachment_quality.bind_count, 2);
        assert_eq!(
            attachment_quality.sql,
            attachment_quality_image_sql!(),
            "attachment witness keeps the owner projection"
        );
        let history = read_statement(RD_STOCK_HISTORY_EXISTS).expect("read kind");
        assert_eq!(history.bind_count, 14);
        assert!(history.sql.ends_with("history"));
        let record = read_statement(RD_COUNT_RECORD_EXISTS).expect("read kind");
        assert_eq!(record.bind_count, 1);
        assert_eq!(record.sql, "SELECT 1 FROM inventory_counts WHERE id=?");
    }

    /// Guards are bounded boolean conditions, never business writes, and the
    /// owner guard wraps the same image literal the read kind returns.
    #[test]
    fn count_attachment_guards_are_fixed_select_conditions() {
        assert_eq!(GUARDS.len(), 26);
        for guard in GUARDS {
            let upper = guard.condition.to_ascii_uppercase();
            assert!(upper.contains("SELECT"), "{}", guard.kind);
            assert!(!upper.contains("INSERT"), "{}", guard.kind);
            assert!(!upper.contains(" UPDATE "), "{}", guard.kind);
            assert!(!upper.contains("DELETE"), "{}", guard.kind);
            assert!(!upper.contains("FOR UPDATE"), "{}", guard.kind);
            assert!(!upper.contains("FOR SHARE"), "{}", guard.kind);
            assert!(!upper.contains("LOCK TABLE"), "{}", guard.kind);
            assert_eq!(
                guard.condition.matches('?').count(),
                guard.bind_count,
                "{}",
                guard.kind
            );
            assert_eq!(
                guard_statement(guard.kind).map(|item| item.kind),
                Some(guard.kind)
            );
        }
        assert_eq!(
            guard_statement(GUARD_COUNT_FILE_OWNER).map(|item| item.condition),
            Some(concat!("(", count_attachment_image_sql!(), ")=?")),
        );
        assert_eq!(
            guard_statement(GUARD_COUNT_FILE_QUALITY_SOURCE).map(|item| item.condition),
            Some(concat!("(", count_attachment_quality_image_sql!(), ")=?")),
        );
        assert!(guard_statement("inventory_guard_unknown").is_none());
    }

    /// Byte-parity pins for the read plans retired from `commerce-facts`,
    /// the four initial-count source adapters and `inventory-counts`. Each hash
    /// is the SHA-256 of the exact SQL the retired TypeScript literal emitted;
    /// a drift in any byte fails this test.
    /// Parity witness for the paged count-history list retired from
    /// `inventory-counts.ts` (`readPage`): the page projection, warehouse/
    /// settings/chart joins and status/query filters are the exact retired
    /// composition, and each variant only changes the current/enforced
    /// visibility outcome over the shared list predicate.
    #[test]
    fn count_history_page_read_plans_match_retired_owner_statement() {
        for kind in [
            INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT,
            INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT,
            INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE,
            INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE,
        ] {
            assert!(is_read(kind), "{kind}");
            let page = read_statement(kind).expect("read kind");
            assert_eq!(page.bind_count, 7, "{kind}");
            assert_eq!(page.sql.matches('?').count(), 7, "{kind}");
            assert!(page.sql.starts_with("SELECT c.*,w.name warehouse_name,chart.base_currency currency,c.updated_at::text AS page_key,"), "{kind}");
            assert!(page.sql.contains("FROM inventory_counts c JOIN commerce_warehouses w ON w.id=c.warehouse_id JOIN commerce_settings s ON s.company_id=c.company_id JOIN finance_charts chart ON chart.id=s.chart_id AND chart.company_id=s.company_id WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?='' OR c.status=?) AND (?='' OR strpos(lower(c.number||' '||w.name||' '||c.reason),lower(?))>0) AND EXISTS(WITH count_list_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM count_list_clock WHERE CASE WHEN EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create'"), "{kind}");
        }
        let current =
            read_statement(INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT).expect("read kind");
        let stale = read_statement(INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE).expect("read kind");
        assert!(current.sql.contains("THEN TRUE AND (CASE WHEN"));
        assert!(current.sql.ends_with("END)"));
        assert!(stale.sql.contains("THEN FALSE AND (CASE WHEN"));
        assert!(stale.sql.contains(" ELSE TRUE END)"));
    }

    /// Parity witness: the Commerce stock/movements page plans are the exact
    /// fragments the retired TypeScript `commerce-page-sources` composed
    /// (Commerce product/warehouse projections and the reserved-stock SUM
    /// inlined), three scoped binds each, for the caller's list-page wrapper.
    #[test]
    fn commerce_page_read_plans_match_retired_owner_statements() {
        for kind in [RD_COMMERCE_STOCK_PAGE, RD_COMMERCE_MOVEMENTS_PAGE] {
            assert!(is_read(kind), "{kind}");
            let page = read_statement(kind).expect("read kind");
            assert_eq!(page.bind_count, 3, "{kind}");
            assert_eq!(page.sql.matches('?').count(), 3, "{kind}");
            assert_eq!(page.scope, "holding", "{kind}");
        }
        let stock = read_statement(RD_COMMERCE_STOCK_PAGE).expect("read kind");
        assert_eq!(
            stock.sql,
            r#"SELECT s.*,s.warehouse_id||':'||s.product_id AS id,p.sku||':'||w.name AS page_key,
      COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0) reserved_milli,
      inventory_quarantined_quantity(s.warehouse_id,s.product_id) quarantined_milli,
      CASE WHEN inventory_quarantined_quantity(s.warehouse_id,s.product_id)>0 THEN 1 ELSE 0 END quality_held,
      COALESCE((SELECT SUM(tl.quantity_milli-tl.received_milli-tl.lost_milli) FROM inventory_transit t JOIN inventory_transit_lines tl ON tl.transit_id=t.id WHERE t.status='in_transit' AND t.target_warehouse_id=s.warehouse_id AND tl.product_id=s.product_id),0) in_transit_milli,
      p.sku,p.name,p.unit,p.tracking_mode,w.name warehouse_name FROM commerce_stock s JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=s.product_id JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id
      WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?)"#
        );
        let movements = read_statement(RD_COMMERCE_MOVEMENTS_PAGE).expect("read kind");
        assert_eq!(
            movements.sql,
            r#"SELECT m.*,m.created_at::text page_key,p.sku,w.name warehouse_name,m.source_number order_number,m.source_id order_id,m.movement_date fulfillment_date
        FROM inventory_ledger m JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=m.product_id JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=m.warehouse_id
        WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?)"#
        );
    }

    #[test]
    fn retired_ts_read_plans_match_owner_literals() {
        use sha2::{Digest, Sha256};
        let cases = [
            (
                RD_ATTACHMENT_MANUFACTURING_COUNT_IMAGE,
                2,
                "4ceea1c19212b911dc76995fd8f3a7443bfa960b8de2f2e36f8f577b0c6cb25c",
            ),
            (
                RD_COUNT_MARKED_EXISTS,
                2,
                "7e10dbfef7a85db5268523e7343be3e87676718b68d1428b564444d801b4f527",
            ),
            (
                RD_INITIAL_COUNT_SOURCE_PROOF,
                4,
                "a827d6f9411094fe5ca64b0e9928b8f246da5305b205352aa2966a74f5c40f67",
            ),
            (
                RD_POS_COUNT_SOURCE_PROOF,
                4,
                "e87ffb50566c32447641abf8aa408b8b2d957f2e41a21191bc5b8641502dc8a0",
            ),
            (
                RD_MANUFACTURING_COUNT_SOURCE_IMAGE,
                4,
                "f00766ea04b1238185293a3f96ebff17e52efefb7ab0fa7ac45423d4f6f030c6",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT,
                3,
                "e521ec2cf92fe0eab161be712601112188d7468415f42cceb53405ebb0f233dd",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT,
                3,
                "1c2dbd5e4e0d95b1032a2e5b43255b971f978d11481151c4d7b4102a5bfccf5b",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT,
                3,
                "045ad675a13dc89250686c48cda5b596a8d28ce5d6faa3a3955f26c6fa7b54f5",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT,
                3,
                "d6bd121edd3dc7865554ce73b99e3b28b35e2205d6bb1f61f41c4a4f050c2d46",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE,
                3,
                "599a45d8b2e3f8a9150c130bc08d944702ae0edd9dbb77c998e14dfa67601a0a",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE,
                3,
                "04f124cf4578edd0eb1fc1b383aebaa9d6833209a305655e5d7ece44412fc72b",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE,
                3,
                "96f68f8b1b9d200e7b33ecdd6a23f7475b2908d93336ebee8730d37381c99b3e",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE,
                3,
                "5a8a52949379ffc674048bb8e52990d613b57b97c9250d2f55668de81dde295b",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_LIST_CONTEXTLESS,
                3,
                "def452257f0a4422099b3856362e7f45b220a4c1963d69a82d4fc36c34a5c54e",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT,
                7,
                "e738bd105a85dd5f8ea4e90533c1aff1881f9b3a6e74d59d9fcace038bf8fc71",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT,
                7,
                "bf4c89cf3c210a609440811dcacb2bdcd438506322cd2064bb452886306a46b9",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE,
                7,
                "a93e1be2fd819b2522030ee8e007b1fa113be68319d0723b9eb02bd313191eb7",
            ),
            (
                INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE,
                7,
                "58a281994654391b7088e3b99b1356a0756f61be37bb6a905fcf67ebde480494",
            ),
            (
                INVENTORY_RD_COUNT_INITIAL_DESTINATIONS,
                4,
                "c296ea59d15e2fc60ca25da0736a0872ec027c14fb677a627ea7d1889b6f36bc",
            ),
            (
                INVENTORY_RD_TRANSIT_SCOPED,
                5,
                "2055af71a8420e49ef85356e6d444810d012e7b4dc7e66558b0529518f501c00",
            ),
            (
                INVENTORY_RD_TRANSIT_LIST,
                4,
                "ee513271ce234e197b95fcdfbff088f5796aeb87c9ee82ceb6687aac984de0d9",
            ),
            (
                INVENTORY_RD_TRANSIT_LINES,
                1,
                "211b207a57d3025513e10b246e7d48d222357df450819a3e046295ea114ecbe5",
            ),
            (
                INVENTORY_RD_LANDED_ATTACHMENT_IMAGE,
                2,
                "a943b343f59de9af98db257e1f28184bd2f82615fca607cb22f498173de662c8",
            ),
            (
                INVENTORY_RD_LANDED_SOURCE,
                4,
                "2a402ce5bdae7464e5f5c9fb225d33805845b5e7ceeea4f94abe03cd578e4b4c",
            ),
            (
                INVENTORY_RD_QUALITY_COUNT_SOURCE,
                4,
                "1917cc45bac5b7d133e407308073a9726a69394c8189c32c35269d0a47559d90",
            ),
            (
                INVENTORY_RD_QUALITY_PRODUCT_ENTRY,
                9,
                "da3b393e0d8163330e05c5908f3fdaf62ccc0f2a780e49209b59a8d8bddd4797",
            ),
            (
                INVENTORY_RD_POS_COUNT_SOURCE_IMAGE,
                4,
                "358cb80ec4ec42d15128b1c42e590c229164e64460364d00fd1374624d78abc1",
            ),
            (
                INVENTORY_RD_INITIAL_ENTRY_INITIAL_HISTORY,
                9,
                "756547583061679e3659e6f61a5ce990da148430dbcf6f83666cae49a90eccb3",
            ),
            (
                INVENTORY_RD_INITIAL_ENTRY_INITIAL_NEW,
                12,
                "4fd5096312691cf3b04265fb8be31a23b440acdb3ae7001740b55ecbf5e5789a",
            ),
            (
                INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_HISTORY,
                9,
                "f45c53bf2710f61abb5f28c6ddc0ea3a01c3a30542109bb39f05a4b8b207752a",
            ),
            (
                INVENTORY_RD_INITIAL_ENTRY_MANUFACTURING_NEW,
                12,
                "8b70ba1e5fd0f01d66bb6e1069ec78108862c961fee4d42258d0b05cf439dd0c",
            ),
            (
                INVENTORY_RD_INITIAL_ENTRY_POS_HISTORY,
                9,
                "2dd69a4f3ec8dc5602c19bd33c7038c950912ea128f071e876d5dae5e331dac9",
            ),
            (
                INVENTORY_RD_INITIAL_ENTRY_POS_NEW,
                12,
                "fe7462225264280057feb0281c0af0d684eeecb5515c4da823f172ebc91b4fb2",
            ),
            (
                INVENTORY_RD_INITIAL_ENTRY_SERVICE_HISTORY,
                9,
                "10155e509c7bff2e316e9faad1527b867b37bb4c82a0afac2d883e31346f2145",
            ),
            (
                INVENTORY_RD_INITIAL_ENTRY_SERVICE_NEW,
                12,
                "8f781407abb4aa8ab9029f490f6111de929da6146ea9e09ae080df33504bdd66",
            ),
            (
                INVENTORY_RD_COUNT_SCOPE_ALLOWED,
                6,
                "6518beb62bb2382c5963495d74633ab091f0ffcc14f2c3c7d3ea73c2861117a9",
            ),
            (
                INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED,
                6,
                "186970a460ef6162efe0f959c7ab3e390ca45161abb2697cd523f6992b20dd7c",
            ),
            (
                INVENTORY_RD_TRANSFER_SCOPE_ALLOWED,
                6,
                "9ac25a7e251cd6cec3cc8fe0787e712992cd25d8799c12f182dbc83b174c0b37",
            ),
            (
                RD_MANUFACTURING_COUNT_SOURCE_PROOF,
                4,
                "984135d7e5cdeb47da2bd91ea0153ae3cac4042b1894c168579c081ac422768d",
            ),
            (
                RD_SERVICE_COUNT_SOURCE_PROOF,
                4,
                "7d213ea0b1884ae1db1afb20165af9ee65d064aa3dbc55e6e16e36047e046613",
            ),
            (
                RD_SERVICE_COUNT_SOURCE_IMAGE,
                4,
                "f3b258fdac4f05cbc1a78203cabea4ebee86f9244a37f046607f802cd550e13c",
            ),
            (
                RD_COUNT_SCOPED,
                4,
                "576f07da21c42d72f77392888ee6884669590cea4d0f0bc77f2000bdbf05a3eb",
            ),
            (
                RD_COUNT_LINES,
                2,
                "a84972a1f5146f6bf2f07a7cf8417c987f2475618ee4306e9ab3654fd550dae7",
            ),
            (
                RD_COUNT_DECISIONS,
                2,
                "b1783196e5ecd575315e44479ad7fcb621d1eb8a74513442d1d163c274738de4",
            ),
            (
                RD_COMMERCE_STOCK_RESERVATIONS,
                3,
                "3d6735da6fac066fd942aaaff880f47169ca85e993bf6e8d98c43d6825ce305d",
            ),
            (
                RD_COMMERCE_LEDGER_HEAD,
                3,
                "b496bdd89e95558db2c73259310767d925fb4a92740fa749a6507dc2e80fef78",
            ),
            (
                RD_COMMERCE_ORDER_LINE_STOCK,
                1,
                "821115bfe08c391f8913edb7f51ab088f25f5619d4a3ee3396756357a39c5f14",
            ),
            (
                RD_COMMERCE_ORDER_RESERVATIONS,
                1,
                "dbe7fe4c95ee9625e98d14ed4ddc97950fc91a1901dd0645b065d604f19d65e4",
            ),
            (
                RD_COMMERCE_LOT_AVAILABILITY,
                2,
                "5548d737c70c0f5c8ed649c182c004a5381d440734b1912b85915b11d57a6b05",
            ),
            (
                RD_COMMERCE_QUALITY_HOLD_LINES,
                1,
                "96869f23e936404bf5959925598575697f1fd9ab745974aac20531304182fc81",
            ),
        ];
        for (kind, binds, hash) in cases {
            let read = read_statement(kind).expect("read kind");
            assert!(is_read(kind), "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(read.scope, "holding", "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(read.sql.as_bytes())),
                hash,
                "{kind}"
            );
        }
        let guards = [
            (
                GUARD_NO_LATER_LEDGER_MOVEMENT,
                3,
                "87b88cd800d00e8ad2de52763bf995de70ae7799b6a22bb27fba30594d4d8a8b",
            ),
            (
                GUARD_NO_LOT_BALANCE,
                2,
                "995dc9f94e60f2a66a042e420ea8713f7e361da226aa1de5ce802da4abb87f86",
            ),
            (
                GUARD_LOT_BALANCE_TUPLE,
                5,
                "82a45db68382385a41317efd71093041962517f215f51366e11650a8932293dd",
            ),
            (
                GUARD_COUNT_AUTHORITY,
                11,
                "8734b028a17a0f04a1538f9699848bcf7065dcb1115709c1caa071e310a86da3",
            ),
            (
                GUARD_TRANSFER_AUTHORITY,
                18,
                "0abc5aec3dc8fdb19c98cdf1cc64e1b38f08a0ab3ecfdebf7b2be113dff44365",
            ),
            (
                GUARD_TRANSIT_AUTHORITY,
                18,
                "24fde5bc6858b26028b738f57b989379277feb32cbd8433308c5819b0da10b62",
            ),
            (
                GUARD_COUNT_FILE_INITIAL_SOURCE_DEV,
                3,
                "577a84091328f66ec4648dfed549ed7239b08c79e4d4a62ef2dca797934b4fa2",
            ),
            (
                GUARD_COUNT_FILE_INITIAL_SOURCE_PROD,
                3,
                "d7c78685a3c99bbe987ad1909bd8e065dc618a1750fb4ad59555cfe4c73c9ba1",
            ),
            (
                GUARD_COUNT_FILE_SERVICE_SOURCE_DEV,
                3,
                "e68f35064fbf90e0d9498630505c018b91359c309b106f69317019f7c66f0149",
            ),
            (
                GUARD_COUNT_FILE_SERVICE_SOURCE_PROD,
                3,
                "1f369b781aad5f9b45d4ee1f2a6985dfdd0a675844a8ecb654a9741d6eadea28",
            ),
            (
                GUARD_COUNT_FILE_POS_SOURCE_DEV,
                3,
                "ed0b650226ad6abe97464b93c09acababd3e2097be56a86f2699d74bde477a63",
            ),
            (
                GUARD_COUNT_FILE_POS_SOURCE_PROD,
                3,
                "fbf4e791328b455aa87489ae38daacaa43d722135720339509123ad12efaf654",
            ),
            (
                GUARD_COUNT_FILE_MANUFACTURING_SOURCE_DEV,
                3,
                "c365c2d11b369f000001ec3d08d0ce481cba4307a565a90e76cfa8ad4168549c",
            ),
            (
                GUARD_COUNT_FILE_MANUFACTURING_SOURCE_PROD,
                3,
                "1ccef71aacbd955c137bfdfb2d8073f7422e026dac8b962f45cbcbb05fa5762b",
            ),
        ];
        for (kind, binds, hash) in guards {
            let guard = guard_statement(kind).expect("guard kind");
            assert_eq!(guard.bind_count, binds, "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(guard.condition.as_bytes())),
                hash,
                "{kind}"
            );
        }
    }

    /// Byte-parity pins for the fixed residual reads moved in r49: attachment
    /// source images, schema readiness, record existence, purchase sources,
    /// commerce lot records and the attachment-owner version guards. Each hash
    /// is the SHA-256 of the exact TypeScript literal the native plan replaced.
    #[test]
    fn residual_fixed_read_plans_match_owner_literals() {
        use sha2::{Digest, Sha256};
        let reads = [
            (
                RD_ATTACHMENT_IMAGE_STOCK_COUNT,
                2,
                "3a38586dcb5ae4485e25e7d0f7da4f86caab2cd6e680a357e9f34657cbda0c02",
            ),
            (
                RD_ATTACHMENT_IMAGE_LANDED_COST,
                2,
                "acb47ad9497af9461af6bbcf77a30e9c280a7b26060e57ff461f444c974375c6",
            ),
            (
                RD_ATTACHMENT_IMAGE_LOT,
                2,
                "036836c46827cd1fad86d6966799e8ff6b996ec6d1d0fa9edec054c2959b2d66",
            ),
            (
                RD_ATTACHMENT_IMAGE_TRANSIT,
                2,
                "a5629c304a13306f2a9692f1ae9c17d957c8c434a027d937e667cea275421c52",
            ),
            (
                RD_ATTACHMENT_IMAGE_TRANSFER,
                2,
                "3dce4afbe9d4a37f03a504ff05d0df7fb5a5a3e396406ec664ea2af2715efb0d",
            ),
            (
                RD_SCHEMA_READY_INITIAL,
                0,
                "8e6bc21c6d5f1da7cdfae0f6f95f35f6e0940d1c27dc5f94cb5054d208851416",
            ),
            (
                RD_SCHEMA_READY_MANUFACTURING,
                0,
                "3f2a83929f0ba5927a4a2e27614a7ac3a2336f72c33594389f3660b4f274da06",
            ),
            (
                RD_SCHEMA_READY_POS,
                0,
                "514ac56a5e239321cf73674c65a3f6808d09eaa60b6a450e0b81e47101975a74",
            ),
            (
                RD_TRANSFER_PURCHASE_SOURCE,
                5,
                "ddc155289c3052c71810b6aa50c03580820bdca8643def2d41b073aebe2447fc",
            ),
            (
                RD_TRANSIT_PURCHASE_SOURCE,
                5,
                "fcb8b71df53dc0c564761a70c2878d05d389f96ba9190d2fea6132a80e5e2abc",
            ),
            (
                RD_RECORD_EXISTS_TRANSFER,
                1,
                "442f71a64fe6572e77e21c4e84fce32c3bd8bca4145809520d076d76e8f53cd0",
            ),
            (
                RD_RECORD_EXISTS_TRANSIT,
                1,
                "a72fc3851adc90618ecdbfebcaa84580f5949185a10789377b434f36501c5453",
            ),
            (
                RD_RECORD_EXISTS_LANDED_COST,
                1,
                "e39707d9d02d95547b9520081a24842010609a10e4f398a5c8d151400875f2b2",
            ),
            (
                RD_COMMERCE_LOT_RECORDS,
                3,
                "c0861bc65018e7de73b04f5c9a56409aea1f7c748c77eb5fb481f65a96ecfc4f",
            ),
        ];
        for (kind, binds, hash) in reads {
            let read = read_statement(kind).expect("read kind");
            assert!(is_read(kind), "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(read.scope, "holding", "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(read.sql.as_bytes())),
                hash,
                "{kind}"
            );
        }
        let guards = [
            (
                GUARD_ATTACHMENT_OWNER_COUNTS,
                3,
                "2c5c55045658c189bc205dffc1c90c84455b5a4643a72e28d3e9ef452fb35fe0",
            ),
            (
                GUARD_ATTACHMENT_OWNER_TRANSFERS,
                3,
                "3354eaeb62d79884f6a37b48931b6d6aec076f90d1199bc4487e7825dc168554",
            ),
            (
                GUARD_ATTACHMENT_OWNER_TRANSFERS_TRANSIT_PARENT,
                10,
                "1583b8bc194bfc67f95fdd7b6ec4f8cc02c545f69906ce564314f2937c52019d",
            ),
            (
                GUARD_ATTACHMENT_OWNER_TRANSIT,
                7,
                "5fc5682dc9260b62272291455aafe5ee9957684fffd402c41b81a8427eccfaa0",
            ),
            (
                GUARD_ATTACHMENT_OWNER_LOTS,
                3,
                "a964c24d02638d3b3368a13bc574d7656d8342e715ed7fcbaa66cca506481529",
            ),
            (
                GUARD_ATTACHMENT_OWNER_LANDED_COSTS,
                3,
                "5157b6925f252e24efb9663a73e0113864bb76bc1539956a828d225db256f8bc",
            ),
        ];
        for (kind, binds, hash) in guards {
            let guard = guard_statement(kind).expect("guard kind");
            assert_eq!(guard.bind_count, binds, "{kind}");
            assert_eq!(guard.condition.matches('?').count(), binds, "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(guard.condition.as_bytes())),
                hash,
                "{kind}"
            );
        }
    }

    /// Byte-parity pins for the transfer options/detail reads, the executive
    /// point reads, the commerce return-allocation reads, the production
    /// material-lot read and the transfer attachment images. Each hash is the
    /// SHA-256 of the exact SQL the retired TypeScript literal emitted.
    #[test]
    fn transfer_executive_commerce_and_attachment_read_plans_match_owner_literals() {
        use sha2::{Digest, Sha256};
        let cases = [
            (
                RD_TRANSFER_OPTION_LOTS,
                3,
                "5b8afab42c969501820be668090673500f4cd0436827d165546abd702d2d3099",
            ),
            (
                RD_TRANSFER_DETAIL_LINES,
                2,
                "702692b09c08d3147cd33f7874a722cc09b366031e05349cc09ebb381bacefc2",
            ),
            (
                RD_TRANSFER_DETAIL_ALLOCATIONS,
                2,
                "68251fd9231a19e1dd2a23f8588475e9fd11b7f45bae0cd12dbbb28f6f9dd962",
            ),
            (
                RD_TRANSFER_DETAIL_DECISIONS,
                2,
                "c80bdf5acda44e6c87f7b185a8a4371d53805599b56f70d25cc1af496976c254",
            ),
            (
                RD_EXECUTIVE_AVAILABLE_STOCK_POINT,
                5,
                "d6d3072b8b1e69a574cf7b1df2fdbc7ad741056f5bae974540180f2e5ab25e09",
            ),
            (
                RD_EXECUTIVE_INVENTORY_SHORTAGE_POINT,
                5,
                "8accc1157ab966f8bd4ebe0af3c92f3c1317464c320883f933c4535197823008",
            ),
            (
                RD_EXECUTIVE_STOCKED_LOCATION_POINT,
                3,
                "7d09f61af85e9982d6e6607d26d6b3914881b4f1243811e4b6db1d63aeb6dafc",
            ),
            (
                RD_EXECUTIVE_INVENTORY_MOVEMENT_POINT,
                6,
                "4f405bea0626bd0a3e24482de44cc4a85fb4b4da002d4b4f12119c020652db6a",
            ),
            (
                RD_COMMERCE_RETURN_ALLOCATIONS_RETURNED,
                1,
                "81c17721f5a183a87416da722a9649240e87be61d16894519be1ca956bee8c64",
            ),
            (
                RD_COMMERCE_RETURN_ALLOCATIONS_ORDER,
                1,
                "8d05fba315cc833d932288d6fc68313d4ee426d90be9b02996afb6825eaa1981",
            ),
            (
                RD_COMMERCE_RETURN_ALLOCATIONS_LINE,
                1,
                "47f496a257559a197f6f8f5cd4d9f6f3ee7eba6c3c0f8393f9d55a9399bf4c2c",
            ),
            (
                RD_PRODUCTION_AVAILABLE_MATERIAL_LOTS,
                3,
                "5c27f8ca8d65c9cf6eec92f5884493d5b2241f5ec844a93d2c888c759982bf41",
            ),
            (
                RD_TRANSFER_ATTACHMENT_IMAGE,
                2,
                "f47e972f64770a09830e1052519dcc1203851fadaf9a03455c305263b97871fe",
            ),
            (
                RD_TRANSIT_ATTACHMENT_IMAGE,
                2,
                "8ac0b7493b2a125dd093211b4377aa780d887333660204189897be778527619a",
            ),
        ];
        for (kind, binds, hash) in cases {
            let read = read_statement(kind).expect("read kind");
            assert!(is_read(kind), "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(read.scope, "holding", "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(read.sql.as_bytes())),
                hash,
                "{kind}"
            );
        }
        let guards = [
            (
                GUARD_COMMERCE_ORDER_LINE_AVAILABLE,
                2,
                "ae0b6469fce542b437ebba62ae6480d38815a65004db5ab7ce054f20ae919e7d",
            ),
            (
                GUARD_TRANSFER_FILE_OWNER,
                3,
                "044bca981b38a8bc0a9b67c3b968360bd041227ee68c8d3731016a0232d057cd",
            ),
            (
                GUARD_TRANSIT_FILE_OWNER,
                3,
                "5c23f8234ff67e2596d72ee51e79be21d2038c7932486e5ae773e44b16dabece",
            ),
        ];
        for (kind, binds, hash) in guards {
            let guard = guard_statement(kind).expect("guard kind");
            assert_eq!(guard.bind_count, binds, "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(guard.condition.as_bytes())),
                hash,
                "{kind}"
            );
        }
    }

    /// The caller-unit lock registry keeps the exact shared table locks.
    #[test]
    fn count_attachment_lock_statements_are_fixed() {
        use sha2::{Digest, Sha256};
        assert_eq!(LOCKS.len(), 22);
        for lock in LOCKS {
            assert!(
                lock.sql.starts_with("LOCK TABLE ") || lock.sql.ends_with(" FOR SHARE"),
                "{}",
                lock.kind
            );
            assert_eq!(
                lock.sql.matches('?').count(),
                lock.bind_count,
                "{}",
                lock.kind
            );
            assert_eq!(
                lock_statement(lock.kind).map(|item| item.kind),
                Some(lock.kind)
            );
        }
        let cases = [
            (
                LOCK_COMPANY_PACKAGE_GRANTS,
                "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE",
                "9d7685f95c72197e69c77248f8e37c174ddb3470c044c0380936934cf2d122bb",
            ),
            (
                LOCK_COUNT_SOURCE_RECEIPTS,
                "LOCK TABLE command_receipts IN SHARE ROW EXCLUSIVE MODE",
                "b7fbc2728fbf3b494eea3420e82c1dfd63a86afa59a258418c55834e08432d02",
            ),
            (
                LOCK_COUNT_SOURCE_INVENTORY,
                "LOCK TABLE inventory_counts,inventory_count_lines,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves,inventory_lots,inventory_lot_balances,inventory_lot_moves,inventory_order_reservations,inventory_quality_holds IN SHARE ROW EXCLUSIVE MODE",
                "fc8ca93928163d9a7ebaca2c7021d5f97988d927c3470161b3d74e72c4cc2aa9",
            ),
            (
                LOCK_COUNT_SOURCE_INVENTORY_LEDGER,
                "LOCK TABLE inventory_ledger,inventory_counts,inventory_count_lines,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves,inventory_lots,inventory_lot_balances,inventory_lot_moves,inventory_order_reservations,inventory_quality_holds IN SHARE ROW EXCLUSIVE MODE",
                "82fdf0c544ada52e168351d73fd81677ea8685f4e69b3b0165f56446e52e7634",
            ),
            (
                LOCK_ATTACHMENT_READ_SOURCES,
                "LOCK TABLE inventory_counts,inventory_count_lines,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves,inventory_transfers,inventory_transfer_lines,inventory_transfer_lot_allocations,inventory_transfer_decisions,inventory_transfer_moves,inventory_transit,inventory_transit_lines,inventory_transit_events,inventory_transit_lots,inventory_transit_lot_events,inventory_landed_costs,inventory_landed_cost_lines,inventory_landed_cost_lots,inventory_landed_cost_events,inventory_landed_cost_moves,inventory_lots,inventory_lot_balances,inventory_lot_moves,inventory_fulfillment_lot_allocations IN SHARE ROW EXCLUSIVE MODE",
                "9c045568781b12ced037b61b1b7f1f2916ed9263bd39d7d940735254a82d4eb2",
            ),
            (
                LOCK_MANUFACTURING_PACKAGE_OBLIGATIONS,
                "LOCK TABLE command_receipts,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves,commerce_stock,inventory_lots,inventory_lot_balances,inventory_counts,inventory_count_lines,inventory_transfers,inventory_transfer_lines,inventory_transit,inventory_transit_lines,inventory_transit_events,inventory_landed_costs,inventory_landed_cost_lines IN SHARE MODE",
                "7d7af636d5dea5e4b2cb87ae13a6ea69a3c391489ef95aab980f285a61cc6ba8",
            ),
            (
                LOCK_POS_PACKAGE_OBLIGATIONS,
                "LOCK TABLE command_receipts,pos_receipts,pos_audit,commerce_stock,inventory_counts,inventory_count_lines,inventory_count_decisions,inventory_adjustment_moves,inventory_transfers,inventory_transfer_lines,inventory_transit,inventory_transit_lines,inventory_transit_events,inventory_landed_costs,inventory_landed_cost_lines IN SHARE MODE",
                "091c3b9b613ca0ceaa7a62e6e164aee2399280c5aa25eb77a92e930aa7863686",
            ),
            (
                LOCK_SALES_PACKAGE_OBLIGATIONS,
                "LOCK TABLE inventory_order_reservations,inventory_lots,inventory_lot_balances,inventory_lot_moves,inventory_fulfillment_lot_allocations,inventory_counts,inventory_count_lines,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves,command_receipts IN SHARE MODE",
                "96cda5b12fa1e1ee93d572d773f13102c3bcc6533b6cde483feb993af3e053ed",
            ),
            (
                LOCK_SUPPLY_PACKAGE_OBLIGATIONS,
                "LOCK TABLE commerce_stock,commerce_warehouses,inventory_lots,inventory_lot_balances,\n inventory_counts,inventory_count_lines,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves,\n inventory_transfers,inventory_transfer_lines,inventory_transfer_decisions,inventory_transfer_moves,inventory_transfer_lot_allocations,\n inventory_transit,inventory_transit_lines,inventory_transit_events,inventory_transit_lots,inventory_transit_lot_events,\n inventory_landed_costs,inventory_landed_cost_lines,inventory_landed_cost_lots,inventory_landed_cost_events,inventory_landed_cost_moves,command_receipts IN SHARE MODE",
                "270149d09ccfe3b2a02314dd8a8a661b3eb6c6aa6b7c5abda7172c9db5c482e0",
            ),
            (
                LOCK_PMS_PACKAGE_OBLIGATIONS,
                "LOCK TABLE commerce_stock,inventory_counts,inventory_count_lines,inventory_transfers,inventory_transfer_lines,inventory_transit,inventory_transit_lines,inventory_transit_events,inventory_landed_costs,inventory_landed_cost_lines IN SHARE MODE",
                "5cb0bcdf1d03fbc444e9d76317b2ad3ded36064e06c53a55fc436dc7d02f029a",
            ),
            (
                LOCK_HOSPITALITY_STOCK,
                "LOCK TABLE commerce_stock IN SHARE MODE",
                "a13535644c68fccb07a95a14b2b3a3979a6f8bfdb09418ebe0eea211f9d1522b",
            ),
            (
                LOCK_COUNT_ATTACHMENT_COUNT,
                "SELECT id FROM inventory_counts WHERE id=? AND company_id=? FOR SHARE",
                "e39ba2247ad035faa63f10061d484282a2ce2de3a2e98b3beeda5e9dd3f58952",
            ),
            (
                LOCK_TRANSFER_ATTACHMENT_TRANSFER,
                "SELECT id FROM inventory_transfers WHERE id=? AND company_id=? FOR SHARE",
                "d0163cc7a7627fcf23be9da6d8aa02081654546fa3edfbe6e6da84dbc5d3d95c",
            ),
            (
                LOCK_TRANSFER_ATTACHMENT_TRANSIT,
                "SELECT id FROM inventory_transit WHERE id=? AND company_id=? FOR SHARE",
                "e76933a7ff12e4fdbdd3af7b3b2b3ac48c35f8af158b7a93c9e7817d7d940261",
            ),
            (
                LOCK_ASSIGNMENT_ROW,
                "SELECT id FROM assignments WHERE id=? AND company_id=? FOR SHARE",
                "7a8aa15bcdbf52ad4f4dd847d48ea625d6b4c34fef35cd50ad7ce4c7ace4080e",
            ),
            (
                INVENTORY_LOCK_COMMERCE_ATTACHMENT_STOCK_SOURCES,
                "LOCK TABLE inventory_order_reservations,inventory_fulfillment_lot_allocations,inventory_lots,inventory_lot_balances IN SHARE ROW EXCLUSIVE MODE",
                "a51d85ee66fa266700baa3de580c73ff5eb247d0724402ced95bd59cc7d9de3b",
            ),
            (
                INVENTORY_LOCK_COMMERCE_OWNER_STOCK_SOURCES,
                "LOCK TABLE inventory_order_reservations,inventory_lots,inventory_lot_balances,inventory_lot_moves,inventory_fulfillment_lot_allocations IN SHARE ROW EXCLUSIVE MODE",
                "8d96f3c2959ecfc8f9e513c89e941d448748e2334de462c6ddff0f0fce6d382d",
            ),
            (
                INVENTORY_LOCK_COMMERCE_OWNER_MOVEMENT_SOURCES,
                "LOCK TABLE inventory_counts,inventory_adjustment_moves,inventory_transfers,inventory_transfer_moves,inventory_transit,inventory_transit_lines,inventory_transit_events IN SHARE MODE",
                "1bf4a034e5a2e2bb652fc15aedd1a7d45f62facf890ab4774474c204aa3118ed",
            ),
            (
                INVENTORY_LOCK_FINANCE_TRANSFER_SOURCES,
                "LOCK TABLE inventory_transfers,inventory_transit,inventory_transit_lines,inventory_transit_events IN SHARE MODE",
                "0443f2f642125ae640790d769e9473af0f9257acae9e3b6a6c21d3bd2885442c",
            ),
            (
                INVENTORY_LOCK_LANDED_COST_SOURCES,
                "LOCK TABLE inventory_landed_costs,inventory_landed_cost_lines,inventory_landed_cost_lots,inventory_landed_cost_events IN SHARE MODE",
                "e736416267418213f35e0d0a830fc8894fbe5167599ce942220274a8a886642a",
            ),
            (
                INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES,
                "LOCK TABLE operational_inventory_consumptions,operational_inventory_consumption_lots,inventory_lots,inventory_lot_moves,commerce_products,commerce_warehouses IN SHARE MODE",
                "5d652017162d018d4d563a1e6e023ee7d5e5f160046bbd90bc89337263e0e315",
            ),
            (
                INVENTORY_LOCK_POSTING_STOCK_SOURCES,
                "LOCK TABLE inventory_counts,inventory_ledger,inventory_lot_balances IN SHARE MODE",
                "0d1463302f466433c422347a3527af7b6a458f03da6c7dd4ada6796eacc7808d",
            ),
        ];
        for (kind, sql, hash) in cases {
            let lock = lock_statement(kind).expect("lock kind");
            assert_eq!(lock.sql, sql, "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(lock.sql.as_bytes())),
                hash,
                "{kind}"
            );
        }
        assert!(lock_statement("inventory_lock_unknown").is_none());
    }

    /// Byte-parity pins for the nine-site inventory slice (r2): supply, sales
    /// (sales/ecommerce), PMS and manufacturing package obligations, the
    /// executive metric projections (breakdown-collapsed), the calendar
    /// transit reads (plain/enforced) and the attachment current-assignment
    /// reads (authority/HR shapes). Each hash is the SHA-256 of the exact
    /// SQL the retired TypeScript statement emitted.
    #[test]
    fn nine_site_inventory_read_plans_match_retired_owner_statements() {
        use sha2::{Digest, Sha256};
        let cases = [
            (
                RD_SUPPLY_PACKAGE_OBLIGATIONS,
                4,
                "044f9eba411caae433e3f37a5ae12c9d0bcf86789e4f1d6ad4ab9942d262ea2f",
            ),
            (
                RD_SALES_PACKAGE_OBLIGATIONS_SALES,
                1,
                "546253787b6ac510ab7afb7deeb082f1903755192cb1d540961ccc285b0c7da2",
            ),
            (
                RD_SALES_PACKAGE_OBLIGATIONS_ECOMMERCE,
                1,
                "7b6f3af624ff84f94d1d52099e14a40a3086b3daf4f058d4f03aabb826ee90d3",
            ),
            (
                RD_PMS_PACKAGE_OBLIGATIONS,
                1,
                "bed9aef727a5e45e78348abc4c1b91872aacc383c4a45918c692a9918d34aa51",
            ),
            (
                RD_MANUFACTURING_PACKAGE_OBLIGATIONS,
                2,
                "3c55a3d0d6ce2423f0a4a1bde80fba933d93bc3f71c7152593d107be3334a468",
            ),
            (
                RD_EXECUTIVE_METRIC_INVENTORY,
                1,
                "062f76c0c2a13987242e8058ab14b6a846b3e4e97de57aea4d6bd4ae354139fc",
            ),
            (
                RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_PRODUCT,
                3,
                "4c0a1a7a389ce418ebedbb3a25d22afdd81a075b3c82dfe0564063e49ab6c8c1",
            ),
            (
                RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_WAREHOUSE,
                3,
                "046ce780f4677f7c4d6ee1418fddf05c10ca5355ebf64b2a922ef4b207553a11",
            ),
            (
                RD_EXECUTIVE_METRIC_AVAILABLE_STOCK_DEFAULT,
                3,
                "1e72e74897066ff4dc0007f889737a38404193a768b04f978534bcd3c90e1233",
            ),
            (
                RD_EXECUTIVE_METRIC_SHORTAGES_PRODUCT,
                3,
                "3f26c04869f0cf3adeb2d952513c07b2a40ccd4e08d3ceb6c6f9e297d1afce12",
            ),
            (
                RD_EXECUTIVE_METRIC_SHORTAGES_WAREHOUSE,
                3,
                "b4f23d1073ffef994fdcc1c196e71dbfec94f1cc9a5f73d9253ccc41c25aba85",
            ),
            (
                RD_EXECUTIVE_METRIC_SHORTAGES_DEFAULT,
                3,
                "845a4f5d7e918d07cc0fafdc0ee7539b6cb1140bb6db46a610ead2ae3c4904a7",
            ),
            (
                RD_EXECUTIVE_METRIC_MOVEMENTS_MOVEMENT_TYPE,
                5,
                "ac57a49ad6e593fcf9b23a3be0f7ac96cbc080e58649b35286e7f06fd4839464",
            ),
            (
                RD_EXECUTIVE_METRIC_MOVEMENTS_WAREHOUSE,
                5,
                "d763a9cade1764b4f8c78984fe6dfded70ab31e1879943900eb0a2212655303c",
            ),
            (
                RD_EXECUTIVE_METRIC_MOVEMENTS_UNIT,
                5,
                "12fbe6bfad427463c31954496d7e7af10a5a0671ad29be19425d0d4157bcf431",
            ),
            (
                RD_EXECUTIVE_METRIC_MOVEMENTS_DEFAULT,
                5,
                "64d31b24b49099f7e99e8fc35eed5d19ab612a555b1ea8cd5f3afd4c31ffb6ee",
            ),
            (
                RD_CALENDAR_TRANSIT_PLAIN,
                17,
                "d5e3d8eb18dbcdc0f6f1359e88143be0024be22a97188f88e89b1d619145c748",
            ),
            (
                RD_CALENDAR_TRANSIT_ENFORCED,
                22,
                "adf680e0b01392b125212b693aa034e8bded3de7a1d7f81e655358de27089e42",
            ),
            (
                RD_ATTACHMENT_CURRENT_PLAIN,
                19,
                "c04f56d9ccdfd65708f99f1e1de246208c7972b691e9767e956442b560c525d6",
            ),
            (
                RD_ATTACHMENT_CURRENT_AUTHORITY,
                25,
                "9cb46f1888330452c5faf4f3a33f423c172c84658ac40f67ac3e900294fa9c25",
            ),
            (
                RD_ATTACHMENT_CURRENT_HR,
                23,
                "9154112477ccadd77d8b7fd5931258f810f36ebbcefdceef849a2c8c3ad2bc7b",
            ),
            (
                RD_ATTACHMENT_CURRENT_AUTHORITY_HR,
                29,
                "e9a17b05d89153f6b6b76b0bd27e0cc27467cb56e04681d572a2e6ab877a5147",
            ),
        ];
        for (kind, binds, hash) in cases {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(read.scope, "holding", "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(read.sql.as_bytes())),
                hash,
                "{kind}"
            );
        }
    }
    #[test]
    fn stock_effect_kinds_are_plannable_writes() {
        for (kind, binds) in [
            ("inventory_stmt_9", 4usize),
            ("inventory_stmt_10", 2usize),
            ("inventory_stmt_11", 7usize),
            ("inventory_stmt_12", 4usize),
            ("inventory_stmt_13", 4usize),
            ("inventory_stmt_14", 3usize),
            ("inventory_stmt_15", 4usize),
        ] {
            let write = write_statement(kind).expect("stock write kind");
            assert_eq!(write.bind_count, binds, "{kind}");
            assert!(write_statement(kind).is_some(), "{kind}");
        }
        assert!(write_statement("inventory_stmt_16").is_none());
    }
    #[test]
    fn attachment_version_steps_match_retired_owner_statements() {
        use sha2::{Digest, Sha256};
        let cases = [
            (
                WR_ATTACHMENT_VERSION_COUNTS,
                3usize,
                "2953802af787d52a0fd2ef4a488ef34e04ba9e60c42bb394b0f052394d4f998c",
            ),
            (
                WR_ATTACHMENT_VERSION_TRANSFERS,
                3usize,
                "68dbe4f21e804532700d3d1fc4a87bfc52855b4788f29599a924f60ea0afdd12",
            ),
            (
                WR_ATTACHMENT_VERSION_TRANSIT,
                3usize,
                "fa3f3afa6779b9943c6a227db1494b0e460a544a6623581e5540a9f72cb900a6",
            ),
            (
                WR_ATTACHMENT_VERSION_LOTS,
                2usize,
                "591333d86970154b7dfb813a616c0bbdd5bcdb8ae9ff65eb84e7b52b74d1d3ce",
            ),
            (
                WR_ATTACHMENT_VERSION_LANDED_COSTS,
                3usize,
                "f13ce36faf558576492d0e06c6dafc73f3a85724959c79fb11302336164c5cb2",
            ),
        ];
        for (kind, binds, hash) in cases {
            let write = write_statement(kind).expect("write kind");
            assert_eq!(write.bind_count, binds, "{kind}");
            assert_eq!(write.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(write.scope, "holding", "{kind}");
            assert!(write.sql.starts_with("UPDATE "), "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(write.sql.as_bytes())),
                hash,
                "{kind}"
            );
            assert!(write_statement(kind).is_some(), "{kind}");
            assert!(read_statement(kind).is_none(), "{kind}");
        }
        assert!(write_statement(RD_ATTACHMENT_OPERATIONAL_TRANSFER).is_none());
        assert!(write_statement("inventory_write_not_registered").is_none());
    }
}
