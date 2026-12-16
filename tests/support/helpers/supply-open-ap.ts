import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";

/** Seed distinct reviewed functional Inventory and goods-clearing references
 * before any receipt is created. A clearing/payable alias is not a valid AP
 * carrying fixture and must not be hidden by an invented FX adjustment. */
export async function prepareOriginalSupplyPostingFixture(database:PostgresDatabase,companyId:string,chartId:string){
 const inventory=`supply-addon-inventory-${crypto.randomUUID()}`,clearing=`supply-addon-clearing-${crypto.randomUUID()}`;
 await database.batch([
  database.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) SELECT ?,id,company_id,?,'Original Supply inventory','asset',base_currency,1,1 FROM finance_charts WHERE id=? AND company_id=?").bind(inventory,inventory,chartId,companyId),
  database.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) SELECT ?,id,company_id,?,'Original goods clearing','liability',base_currency,1,1 FROM finance_charts WHERE id=? AND company_id=?").bind(clearing,clearing,chartId,companyId),
  database.prepare("UPDATE commerce_settings SET inventory_account_id=?,clearing_account_id=? WHERE company_id=?").bind(inventory,clearing,companyId),
 ]);
}

// OC738: openOriginalSupplyPayable was retired with the deleted
// supplier-bill-oracle writers (captureSupplierBill/decideSupplierBill have
// no TS successor; the Rust supplier_bill_command_http owns capture/decide
// and is covered by the Rust supplier-bill suites). It had no remaining
// consumers; prepareOriginalSupplyPostingFixture above is retained.
