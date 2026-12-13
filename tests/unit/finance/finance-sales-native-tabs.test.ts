import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const financeAdapter = 'modules/finance/server/src/adapters/sales_receipts_list.rs';
const financeHttp = 'modules/finance/server/src/adapters/sales_receipts_list_http.rs';
const commerceAdapter = 'modules/commerce/server/src/adapters/sales_documents.rs';
const commerceHttp = 'modules/commerce/server/src/adapters/sales_documents_http.rs';

describe('finance sales native tabs (receipts list + quotations/orders documents)', () => {
  it('pins the TS contracts the native handlers mirror', () => {
    const sales = read('modules/finance/server/src/adapters/sales.ts');
    // receipts branch: settled-or-issued receipt payments now served by the
    // native Rust receipts-list handler; sales.ts delegates via lane5.
    expect(sales).not.toContain("FROM finance_payments p LEFT JOIN finance_customer_receipts r");
    expect(sales).toContain('FINANCE_LANE5_RD_SALES_RECEIPTS_LIST');
    const receiptsOwner = read(financeAdapter);
    expect(receiptsOwner).toContain("FROM finance_payments p LEFT JOIN finance_customer_receipts r");
    expect(receiptsOwner).toContain("CASE WHEN p.status IN ('cancelled','reversed','voided') THEN 'cancelled' WHEN r.id IS NULL THEN 'ready' ELSE 'issued' END");
    // quotations/orders branch: view mapping and permission gate
    expect(sales).toContain('if (!hasPermission(actor, "commerce.read")) return { query, summary: summary.results, received: received.results, page: null, permissionRequired: "commerce.read" };');
    expect(sales).toContain('commerceSalesDocuments(actor, { view: query.tab === "quotations" ? "quote" : "sales"');
    const pages = read('modules/commerce/server/src/adapters/commerce-pages.ts');
    expect(pages).toContain('export async function commerceSalesDocuments(actor: WorkContext, query: { view: "sales" | "quote"');
    expect(pages).toContain('requireCommercePurchasedRead(database,actor,query.view)');
    expect(pages).toContain("'commerce_rd_orders_page_rows'");
    expect(pages).toContain('nativeCommerceReadAll');
  });

  it('routes GET receipts list to the native Finance receipts-list handler', () => {
    for (const path of [financeAdapter, financeHttp]) {
      expect(existsSync(resolve(root, path)), path).toBe(true);
    }
    const adapter = read(financeAdapter);
    expect(adapter).toContain('pub async fn read_sales_receipts_list(');
    expect(adapter).toContain('pub async fn lock_sales_receipts_list_sources(');
    expect(adapter).toContain('The native sales receipts list serves the receipts tab.');
    expect(adapter).toContain("p.kind='receipt' AND (p.status='settled' AND j.status='posted' OR r.id IS NOT NULL)");
    expect(adapter).toContain("'receipt_id',r.id");
    expect(adapter).toContain("COALESCE(r.document_number,p.payment_number)");
    expect(adapter).toContain("'total_minor',p.amount_minor");
    expect(adapter).toContain("($9!='received' OR p.status='settled' AND j.status='posted')");
    expect(adapter).toContain("o.kind='sales'");
    expect(adapter).toContain('pub struct SalesReceiptsList {');
    expect(adapter).toContain('pub permission_required: Option<String>,');
    expect(adapter).toContain('permission_required: None,');
    const http = read(financeHttp);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/finance/sales/receipts"');
    expect(http).toContain('pub fn finance_sales_receipts_list_http_router(');
    expect(http).toContain('pub trait FinanceSalesReceiptsListHttpBackend');
  });

  it('routes quotations and orders reads to the native Commerce sales-documents handler', () => {
    for (const path of [commerceAdapter, commerceHttp]) {
      expect(existsSync(resolve(root, path)), path).toBe(true);
    }
    const adapter = read(commerceAdapter);
    expect(adapter).toContain('pub async fn read_sales_documents(');
    expect(adapter).toContain('pub async fn lock_sales_documents_sources(');
    expect(adapter).toContain('matches!(query.view.as_str(), "quote" | "sales")');
    expect(adapter).toContain("FROM commerce_orders o JOIN finance_parties p ON p.id=o.party_id");
    expect(adapter).toContain("AND o.kind=$4");
    expect(adapter).toContain("'party_name',p.name");
    expect(adapter).toContain("'page_key',o.created_at::text");
    expect(adapter).toContain('"nextCursor": next_cursor');
    expect(adapter).toContain('"previousCursor": previous_cursor');
    expect(adapter).toContain('"hasMore": has_more');
    // TS page scope omits an empty status; the hash must stay sensitive to it
    expect(adapter).toContain('if !query.status.is_empty()');
    const http = read(commerceHttp);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/commerce/sales-documents"');
    expect(http).toContain('pub fn commerce_sales_documents_http_router(');
    expect(http).toContain('pub trait CommerceSalesDocumentsHttpBackend');
    expect(http).toContain('requireCommercePurchasedRead');
  });

  it('keeps the TS route subpath arms and live SSR presenters on salesWorkspace; GET root is Rust-owned', () => {
    const route = read('platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/sales/[[...path]]/route.ts');
    expect(route).not.toContain('salesWorkspace(actor, raw)');
    expect(route).not.toContain('nativeSalesInvoiceList');
    expect(read('modules/finance/server/src/adapters/sales_workspace_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/sales"');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('finance_sales_workspace_http_router_with_origin_policy(');
    expect(read('platform/composition/src/finance_journal_detail_http.rs')).toContain('FinanceSalesWorkspaceBackend');
    // N371: commerce purchase admission wired in the port path (TS requireCommercePurchasedRead parity).
    const journalDetail = read('platform/composition/src/finance_journal_detail.rs');
    expect(journalDetail).toContain('package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")');
    expect(journalDetail).toContain('"sales.quotes"');
    expect(journalDetail).toContain('"sales.orders"');
    expect(journalDetail).toContain('CapabilityPurpose::History');
    expect(journalDetail).toContain('PgCompanyPurchaseReader::new(');
    const presenter = read('platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/finance/sales/screen.tsx');
    expect(presenter).toContain('salesWorkspace(actor, search)');
    for (const tab of ['quote', 'sales', 'receipts']) {
      const screen = read(`platform/workplace/src/routes/holdings/[holdingSlug]/finance/documents/sales/${tab}/_screen.tsx`);
      expect(screen).toContain('salesWorkspace(actor, search)', tab);
    }
  });
});
