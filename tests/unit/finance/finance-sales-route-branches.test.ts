import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routePath = 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/sales/[[...path]]/route.ts';
const route = () => read(routePath);
const http = () => read('platform/composition/src/finance_journal_detail_http.rs');
const composition = () => read('platform/composition/src/private_development_api.rs');

describe('finance sales nested route branches (native pins and TS-only blockers)', () => {
  it('keeps the Next route and finance and sales app re-exports while any branch is not gateway-served', () => {
    expect(existsSync(resolve(root, routePath))).toBe(true);
    for (const app of ['finance', 'sales']) {
      const reExport = `apps/${app}/src/app/api/v1/holdings/[holdingSlug]/finance/sales/[[...path]]/route.ts`;
      expect(existsSync(resolve(root, reExport)), reExport).toBe(true);
      expect(read(reExport)).toContain('export { GET } from "@erpx/platform-workplace/routes/api/v1/holdings/[holdingSlug]/finance/sales/[[...path]]/route";');
    }
  });

  it('routes GET invoices list to the native sales invoice list and fails closed with 503', () => {
    // GET root (incl. tab=invoices) is gateway-owned by the Rust sales workspace (N368).
    expect(route()).not.toContain('query.tab === "invoices"');
    expect(route()).not.toContain('nativeSalesInvoiceList(nativeActor(actor, holdingSlug), holdingSlug, {tab: "invoices"');
    expect(http()).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/invoices"');
    expect(http()).toContain('get(sales_invoice_list::<C>).post(create_sales_invoice::<C>)');
    expect(read('modules/finance/server/src/adapters/sales_invoice_list.rs')).toContain('pub async fn read_sales_invoice_list');
    expect(read('modules/finance/server/src/adapters/sales_invoice_list.rs')).toContain('The native sales invoice list serves the invoices tab.');
    expect(read('modules/finance/ui/src/adapters/server/native-sales-invoice-list.ts')).toContain('ERPX_NATIVE_FINANCE_JOURNAL_CONFIG');
  });

  it('keeps GET sales defaults on the native workspace handler; POST arms deleted after the gateway pin', () => {
    expect(route()).toContain('nativeSalesDefaultsWorkspace(nativeActor(actor, holdingSlug), holdingSlug)');
    expect(route()).toContain('path[0] === "defaults" && path.length === 1');
    // POST defaults/decide arms deleted after the gateway pin (N258); GET arm stays for SSR.
    expect(route()).not.toContain('nativeSalesDefaultsPrepare');
    expect(route()).not.toContain('nativeSalesDefaultsDecide');
    expect(http()).toContain('get(sales_defaults_workspace::<C>).post(prepare_sales_defaults::<C>)');
    expect(http()).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/defaults/{id}/decide"');
    const owner = read('modules/finance/server/src/adapters/sales_defaults.rs');
    expect(owner).toContain('pub async fn read_sales_defaults(');
    expect(owner).toContain('pub async fn prepare_sales_defaults(');
    expect(owner).toContain('pub async fn decide_sales_defaults(');
    expect(read('modules/finance/ui/src/adapters/server/native-sales-defaults.ts')).toContain('ERPX_NATIVE_FINANCE_SALES_DEFAULTS_CONFIG');
    expect(read('modules/finance/ui/src/adapters/server/native-sales-defaults.ts')).toContain('ERPX_NATIVE_FINANCE_JOURNAL_CONFIG');
  });

  it('has no POST invoices-create or POST receipts-issue handler arms after the gateway pins', () => {
    // POST arms deleted after the gateway pins (N258); Rust routes below stay pinned.
    expect(route()).not.toContain('nativeSalesInvoiceCreate');
    expect(route()).not.toContain('nativeSalesReceiptIssue');
    expect(http()).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/receipts/{id}/issue"');
    expect(http()).toContain('post(issue_sales_receipt::<C>)');
    expect(read('modules/finance/server/src/adapters/sales_invoice_create.rs')).toContain('pub async fn create_sales_invoice(');
    expect(read('modules/finance/server/src/adapters/sales_receipts.rs')).toContain('pub async fn issue_customer_receipt(');
    expect(read('modules/finance/ui/src/adapters/server/native-sales-receipt.ts')).toContain('ERPX_NATIVE_FINANCE_SALES_RECEIPT_CONFIG');
  });

  it('routes GET receipt detail and export through the two native receipt transports', () => {
    expect(route()).toContain('process.env.ERPX_NATIVE_FINANCE_SERVICE_PAYMENT_CONFIG!==undefined');
    expect(route()).toContain("nativeServiceCustomerReceiptReadback(request,actor,holdingSlug,path[1],path[2]==='export')");
    expect(route()).toContain('requireNativeSalesReceiptExport(request,actor,holdingSlug,path[1])');
    expect(route()).toContain('requireNativeSalesReceipt(actor,holdingSlug,path[1],request.headers)');
    expect(http()).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/receipts/{id}"');
    expect(http()).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/receipts/{id}/export"');
    expect(http()).toContain('get(sales_receipt::<C>)');
    expect(http()).toContain('get(export_sales_receipt::<C>)');
    const serviceHttp = read('platform/composition/src/finance_service_receipt_http.rs');
    expect(serviceHttp).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/receipts/{id}/workspace"');
    expect(serviceHttp).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/receipts/{id}/runtime"');
    const owner = read('modules/finance/server/src/adapters/sales_receipts.rs');
    expect(owner).toContain('pub async fn read_customer_receipt(');
    expect(owner).toContain('pub async fn export_customer_receipt(');
  });

  it('mounts the journal read router and admits the sales POST arms in the private boundary', () => {
    expect(composition()).toContain('finance_journal_read_router(');
    expect(composition()).toContain('let finance_sales_receipts =');
    expect(composition()).toContain('let finance_sales_defaults =');
    expect(composition()).toContain('let finance_sales_invoice_create =');
  });

  it('routes the workspace root tabs quotations, orders, and receipts list to the Rust sales workspace', () => {
    expect(route()).not.toContain('salesWorkspace(actor, raw)');
    expect(read('modules/finance/server/src/adapters/sales_workspace_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/sales"');
    expect(composition()).toContain('finance_sales_workspace_http_router_with_origin_policy(');
    const sales = read('modules/finance/server/src/adapters/sales.ts');
    expect(sales).toContain('export async function salesWorkspace(actor: WorkContext, raw: z.input<typeof salesQuerySchema>)');
    expect(sales).toContain('query.tab === "quotations" || query.tab === "orders"');
    expect(sales).toContain('commerceSalesDocuments(actor, { view: query.tab === "quotations" ? "quote" : "sales"');
    expect(sales).not.toContain('FROM finance_payments p LEFT JOIN finance_customer_receipts r');
    expect(sales).toContain('FINANCE_LANE5_RD_SALES_RECEIPTS_LIST');
    expect(read('modules/finance/server/src/adapters/sales_receipts_list.rs')).toContain('FROM finance_payments p LEFT JOIN finance_customer_receipts r');
    const invoiceList = read('modules/finance/server/src/adapters/sales_invoice_list.rs');
    expect(invoiceList).toContain('FINANCE_SALES_TAB_UNSUPPORTED');
    expect(invoiceList).not.toContain('quotations');
  });

  it('keeps salesWorkspace alive for SSR presenters so the TS workspace fn is not deletable', () => {
    const presenter = read('platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/finance/sales/screen.tsx');
    expect(presenter).toContain('salesWorkspace(actor, search)');
    for (const tab of ['quote', 'sales', 'receipts']) {
      const screen = read(`platform/workplace/src/routes/holdings/[holdingSlug]/finance/documents/sales/${tab}/_screen.tsx`);
      expect(screen).toContain('salesWorkspace(actor, search)', tab);
    }
  });

  it('pins gateway entries for the nine finance sales paths including the bare root', () => {
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as unknown;
    for (const path of [
      'finance/sales',
      'finance/sales/invoices',
      'finance/sales/defaults',
      'finance/sales/defaults/{id}/decide',
      'finance/sales/receipts/{id}',
      'finance/sales/receipts/{id}/export',
      'finance/sales/receipts/{id}/issue',
    ]) {
      expect(JSON.stringify(gateway), path).toContain(path);
    }
    // The bare root is gateway-owned: GET finance/sales serves the Rust sales workspace (N368).
    expect(JSON.stringify(gateway)).toContain('"finance/sales"');
    expect(read('modules/finance/server/src/adapters/sales_workspace_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/sales"');
  });
});
