//! Source leases for the original Supplier Bill attachment read transaction.
//!
//! Acquire the table leases on the fresh serializable Holding connection,
//! before the first data query. Once the current Company is selected, acquire
//! its purchase advisory lock and grant rows on that same connection before
//! evaluating the invoice, receipt lineage, purchase history or private bytes.

use erpx_commercial_server::public::purchase_command_boundary::lock_company_purchase_advisory_sources;
use erpx_field_service_server::public::finance_lineage::field_finance_source_read_locks;
use erpx_platform_administration_server::public::{
    scheduled_engineering_sources::lock_scheduled_engineering_sources,
    scheduled_release_sources::lock_scheduled_release_sources,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

const PACKAGE_SETTLEMENT_LOCKS: &[&str] = &[
    "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    // Retain the nested package writer fence at the start of the Finance
    // document leases; no Company advisory SELECT belongs in this stage.
    "LOCK TABLE company_package_grants IN ROW EXCLUSIVE MODE NOWAIT",
    // The native read-only purchase witness fences retained rights as well.
    "LOCK TABLE company_package_history_rights IN SHARE MODE NOWAIT",
];

// In order: Commerce Finance, Inventory Quality and landed cost, Inventory
// transfers, Maintenance/Assets, and Manufacturing planning and settlement.
const FINANCE_DOCUMENT_SOURCE_LOCKS: &[&str] = &[
    "LOCK TABLE commerce_orders,commerce_fulfillments,commerce_returns,finance_customer_receipts,finance_allocations,finance_refund_instructions,finance_supplier_batches,finance_supplier_instructions IN SHARE MODE NOWAIT",
    "LOCK TABLE commerce_orders,commerce_order_lines,commerce_fulfillments,commerce_fulfillment_lines,inventory_fulfillment_lot_allocations,commerce_returns,commerce_return_lines,commerce_return_lot_allocations IN SHARE MODE NOWAIT",
    "LOCK TABLE inventory_quality_holds,inventory_quality_disposition_events,inventory_counts,inventory_count_lines,inventory_count_lot_lines IN SHARE MODE NOWAIT",
    "LOCK TABLE commerce_orders,commerce_order_lines,commerce_warehouses,commerce_fulfillments,commerce_fulfillment_lines,inventory_fulfillment_lot_allocations IN SHARE MODE NOWAIT",
    "LOCK TABLE inventory_landed_costs,inventory_landed_cost_lines,inventory_landed_cost_lots,inventory_landed_cost_events IN SHARE MODE NOWAIT",
    "LOCK TABLE inventory_transfers,inventory_transit,inventory_transit_lines,inventory_transit_events IN SHARE MODE NOWAIT",
    "LOCK TABLE operational_inventory_consumptions,maintenance_work_orders,operational_assets IN SHARE MODE NOWAIT",
    "LOCK TABLE planning_scenarios,planning_recommendations,planning_scenario_events,planning_resource_allocations,production_resources,production_resource_calendar IN SHARE MODE NOWAIT",
    "LOCK TABLE manufacturing_specifications,manufacturing_specification_lines,manufacturing_specification_operations,manufacturing_orders,manufacturing_order_events,manufacturing_accounting_profiles,manufacturing_order_postings,manufacturing_cost_movements IN SHARE MODE NOWAIT",
    // Finance history checks these exact POS and Hotel invoice identities
    // before deciding whether Purchase inventory valuation can be used.
    "LOCK TABLE pos_sales IN SHARE MODE NOWAIT",
    "LOCK TABLE pms_properties,pms_documents IN SHARE MODE NOWAIT",
];

// Original Commerce receipt/Finance/Inventory/POS sources, Files sources, and
// the denial-permission source. These retain write-capable leases for relations
// a deferred access audit can affect.
const ATTACHMENT_SOURCE_LOCKS: &[&str] = &[
    "LOCK TABLE commerce_orders,commerce_order_lines,commerce_fulfillments,commerce_fulfillment_lines,commerce_fulfillment_evidence,commerce_returns,commerce_return_lines,commerce_return_lot_allocations,commerce_return_stock_moves,commerce_goods_valuations,commerce_invoice_goods_carrying,commerce_stock,commerce_stock_moves,commerce_products,commerce_warehouses IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    "LOCK TABLE finance_journals,finance_journal_lines,finance_accounts,finance_book_postings,finance_book_rules IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    "LOCK TABLE finance_parties,finance_invoices,finance_invoice_line_versions,finance_payments,finance_allocations,finance_refund_obligations,finance_refund_instructions IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    "LOCK TABLE inventory_order_reservations,inventory_fulfillment_lot_allocations,inventory_lots,inventory_lot_balances IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    "LOCK TABLE pos_catalog,pos_register_catalog,pos_registers IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    "LOCK TABLE attachment_links,attachment_sets,attachments,upload_intents,attachment_scan_attempts IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    "LOCK TABLE iam_permissions IN SHARE MODE NOWAIT",
];

const QUEUED_AUTHORITY_LOCKS: &[&str] = &[
    "LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,iam_revoked_sessions,iam_emergency_sessions,active_work_contexts,iam_access_subjects,um_attributes,um_values,um_groups,um_memberships,um_policies,um_attachments,um_candidates IN SHARE MODE NOWAIT",
    "LOCK TABLE organization_nodes,authority_seats,organization_positions IN SHARE MODE NOWAIT",
    "LOCK TABLE hr_people,hr_engagements,people_access_cutoffs,people_lifecycle_cases,people_lifecycle_grants,people_package_revisions,people_applied_packages,people_provision_operations,people_provision_grants IN SHARE MODE NOWAIT",
];

/// Query-free source preparation. A contended lease aborts the transaction;
/// the Holding unit of work retries the complete transaction with a fresh
/// snapshot, including when its native IAM preparation holds earlier locks.
pub async fn lock_supplier_bill_attachment_sources(
    connection: &mut PgConnection,
    scheduled_release: bool,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("SUPPLIER_BILL_FILE_READ_TRANSACTION_REQUIRED").into());
    }

    lock_statements(connection, PACKAGE_SETTLEMENT_LOCKS).await?;
    for statement in field_finance_source_read_locks() {
        // The fixed Field owner contract is embedded at compile time.
        let nonblocking = format!("{statement} NOWAIT");
        lock_statement(connection, &nonblocking).await?;
    }
    lock_statements(connection, FINANCE_DOCUMENT_SOURCE_LOCKS).await?;
    lock_statements(connection, ATTACHMENT_SOURCE_LOCKS).await?;
    lock_statements(connection, QUEUED_AUTHORITY_LOCKS).await?;

    if scheduled_release {
        lock_statement(
            connection,
            "LOCK TABLE company_feature_rollouts IN SHARE MODE NOWAIT",
        )
        .await?;
        lock_scheduled_release_sources(connection).await?;
        lock_scheduled_engineering_sources(connection).await?;
    }
    Ok(())
}

/// These statements may establish a data snapshot. Call only after all
/// query-free leases are held and the current Company has been identified.
pub async fn lock_supplier_bill_attachment_company_grants(
    connection: &mut PgConnection,
    company_id: &CompanyId,
) -> Result<(), Error> {
    lock_company_purchase_advisory_sources(connection, company_id).await
}

async fn lock_statements(connection: &mut PgConnection, statements: &[&str]) -> Result<(), Error> {
    for statement in statements {
        lock_statement(connection, statement).await?;
    }
    Ok(())
}

async fn lock_statement(connection: &mut PgConnection, statement: &str) -> Result<(), Error> {
    // Only this module's fixed statements and the embedded Field contract
    // reach this helper. None of these locks is built from request values.
    sqlx::query(AssertSqlSafe(statement))
        .execute(connection)
        .await
        .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(())
}
