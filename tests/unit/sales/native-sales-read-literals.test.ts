import { readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const transport = read('native-sales-read.ts');
const calendar = read('calendar-customer-followups-facts.ts');
const metric = read('metric-purchases.ts');
const obligations = read('package-obligations.ts');
const executive = read('executive-followup-evidence-sources.ts');
const followupWork = read('followup-work.ts');
const commerceFacts = read('commerce-facts.ts');
const pricingPurchases = read('pricing-purchases.ts');
const pricing = read('pricing.ts');
const commerceOwner = read('commerce-owner-sources.ts');
const workflowNotification = read('workflow-notification-source.ts');
const followupPurchases = read('followup-purchases.ts');
const customers = read('customers.ts');

const deleted = [
  'SALES_RD_CALENDAR_FOLLOWUPS_TRUE',
  'SALES_RD_CALENDAR_FOLLOWUPS_PURCHASE_READ',
  'SALES_RD_CALENDAR_FOLLOWUPS_PURCHASE_DENY',
  'SALES_RD_FOLLOWUP_METRIC_PROJECTION',
  'SALES_RD_FOLLOWUP_METRIC_SOURCE',
  'SALES_RD_METRIC_AUTHORITY',
  'SALES_RD_PACKAGE_SETTLEMENT_SALES',
  'SALES_RD_PACKAGE_SETTLEMENT_ECOMMERCE',
  'SALES_LOCK_PACKAGE_OBLIGATIONS',
  'SALES_RD_PRICE_LIST_ACTIVE',
  'SALES_RD_PRICE_LIST_ITEMS_ACTIVE',
  'SALES_GUARD_PRICE_LIST_ACTIVE',
  'SALES_RD_PRICING_SCOPE_READ',
  'SALES_RD_PRICING_SCOPE_SALES',
  'SALES_RD_FOLLOWUP_EVIDENCE_PREFIX',
  'SALES_RD_NOTIFICATION_BY_FULFILLMENT',
  'SALES_LOCK_PRICE_LIST_SOURCES',
] as const;

describe('Sales native read kind literals (lane471 round 3, lane478 round 4, lane484 round 5)', () => {
  test('calendar, metric and package consumers carry string literals', () => {
    expect(calendar).toContain("'sales_rd_calendar_followups_purchase_read':'sales_rd_calendar_followups_purchase_deny'");
    expect(calendar).toContain("'sales_rd_calendar_followups_true'");
    expect(metric).toContain('return {args:enforced?[actor.assignmentId,actor.userId,actor.role,actor.assignmentId]:[] as unknown[]};');
    expect(metric).not.toContain('sales_rd_followup_metric_projection');
    expect(metric).not.toContain('sales_rd_followup_metric_source');
    expect(metric).toContain("'sales_rd_metric_authority'");
    expect(obligations).toContain("const kind=selection==='ecommerce'?'sales_rd_package_settlement_ecommerce':'sales_rd_package_settlement_sales';");
    expect(obligations).toContain("nativeSalesLock('sales_lock_package_obligations',[],database)");
    // Price-list facts page at 500 on the cursor over the Rust
    // read-execute pool on every handle (locked editor and overview
    // alike); the old single-call binds are gone.
    expect(commerceFacts).toContain("nativeSalesReadRows<Row>('sales_rd_price_list_active'");
    expect(commerceFacts).toContain("nativeSalesReadRows<Row>('sales_rd_price_list_items_active'");
    expect(commerceFacts).not.toContain('isOwnedTransactionDatabase');
    expect(commerceFacts).not.toContain('nativeSalesReadAll');
    expect(commerceFacts).not.toContain("nativeSalesReadAll<Row>('sales_rd_price_list_active',[facts.companyId],db)");
    expect(commerceFacts).not.toContain("nativeSalesReadAll<Row>('sales_rd_price_list_items_active',[facts.companyId],db)");
    expect(commerceFacts).toContain("nativeSalesGuard(db,facts.key,facts.guardId,'sales_guard_price_list_active',facts.values)");
    expect(pricingPurchases).toContain("const kind=permission==='commerce.sales'?'sales_rd_pricing_scope_sales':'sales_rd_pricing_scope_read';");
    expect(commerceOwner).toContain("nativeSalesLockContract('sales_lock_price_list_sources',database)");
    expect(commerceOwner).not.toContain('SALES_LOCK_PRICE_LIST_SOURCES');
  });

  test('deleted constants are gone from transport and consumers, with no dynamic kind', () => {
    for (const name of deleted) {
      expect(transport).not.toContain(name);
      expect(calendar).not.toContain(name);
      expect(metric).not.toContain(name);
      expect(obligations).not.toContain(name);
      expect(commerceFacts).not.toContain(name);
      expect(pricingPurchases).not.toContain(name);
    }
    for (const source of [calendar, metric, obligations, commerceFacts, pricingPurchases, commerceOwner]) {
      expect(source).not.toContain('`sales_rd_');
      expect(source).not.toContain('`sales_lock_');
      expect(source).not.toContain("sales_rd_${");
      expect(source).not.toContain('sales_rd_\' +');
    }
  });

  test('purchase-authority family executes in Rust; guard stays caller-unit', () => {
    expect(followupPurchases).toContain("nativeSalesReadRows<{allowed:boolean}>('sales_rd_followup_authority'");
    expect(followupPurchases).not.toContain("nativeSalesReadFirst<{allowed:boolean}>('sales_rd_followup_authority'");
    expect(followupPurchases).not.toContain("nativeSalesReadFirst<Record<string,unknown>>('sales_rd_followup_guard',[id],database)");
    expect(pricingPurchases).toContain("nativeSalesReadRows<{allowed:boolean}>(kind,[actor.assignmentId,actor.userId,actor.role,actor.companyId])");
    expect(pricingPurchases).not.toContain('nativeSalesReadFirst');
    expect(metric).toContain("nativeSalesReadRows<{allowed:boolean}>('sales_rd_metric_authority'");
    expect(metric).not.toContain('nativeSalesReadFirst');
    // Followup filter chunks the joined id bind into batches of at
    // most 500 ids on the pool read-execute transport (F1), so each
    // execute returns at most the chunk size and the merged map
    // preserves the complete filtered set; no caller-unit read left.
    expect(followupPurchases).toContain('i+=500');
    expect(followupPurchases).toContain('ids.slice(i,i+500)');
    expect(followupPurchases).not.toContain('nativeSalesReadAll');
  });

  test('bounded presenter family executes in Rust; list pages in Rust', () => {
    expect(executive).toContain("nativeSalesReadRows<Row>(kind, [...args, ...purchase.args, id, from, to, beforeDate])");
    expect(executive).not.toContain("nativeSalesReadFirst<Row>(kind,[...args(a),...purchase.args,id,from,to,beforeDate],write)");
    expect(executive).not.toContain('nativeSalesReadFirst');
    expect(customers).toContain("nativeSalesReadRows<Row>(kind,[...s.args,...purchase.args,id])");
    expect(customers).not.toContain("nativeSalesReadAll<Row>(kind,[...s.args,...purchase.args,id],write)");
    // Followup list pages the pool read-execute transport on the
    // (due_date,id) cursor (page size 500) until a short page, so the
    // complete set is preserved with no caller-unit execution.
    expect(followupWork).toContain('nativeSalesReadRows<Row>(kind, [...binds, due, due, cursor, 500])');
    expect(followupWork).toContain('const binds = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId, ...purchase.args, null, null, null, null];');
    expect(followupWork).not.toContain('nativeSalesReadAll<Row>(kind,[...args(a),...purchase.args,id??null,id??null,orderId??null,orderId??null],db)');
    expect(customers).toContain('nativeSalesReadRows<Row>(kind,[...binds,due,due,cursor,500])');
    expect(customers).not.toContain("nativeSalesReadAll<Row>(kind,[...s.args,...purchase.args,null,null,id,id],write)");
  });

  test('followup heads execute in Rust; ids read pages in Rust', () => {
    // Heads statements are DISTINCT ON (party_id) over the joined id
    // bind; the only callers pass a directory page (finance PAGE_SIZE
    // 30) or one profile id, so at most 30 rows return.
    expect(customers).toContain("nativeSalesReadRows<{ party_id: string; id: string; due_date: string; next_action: string; order_id: string }>(kind,[...s.args,...purchase.args,ids.join(',')])");
    expect(customers).not.toContain("nativeSalesReadAll<{ party_id: string; id: string; due_date: string; next_action: string; order_id: string }>(kind,[...s.args,...purchase.args,ids.join(',')],write)");
    expect(customers).toContain('if(!ids.length)return [];');
    // The ids read pages the same list kinds on the (due_date,id)
    // cursor until a short page; the complete id set is preserved.
    expect(customers).toContain('nativeSalesReadRows<Row>(kind,[...binds,due,due,cursor,500])');
    expect(customers).not.toContain("nativeSalesReadAll<Row>(kind,[...s.args,...purchase.args,null,null,id,id],write)");
  });

  test('executive search and pricing-resolver families execute in Rust; calendar pages in Rust; package stays caller-unit', () => {
    expect(executive).toContain('nativeSalesReadRows<FollowupRow>(kind,values)');
    expect(executive).not.toContain('nativeSalesReadAll');
    expect(executive).toContain('salesFollowupMetricSource(db,actor)');
    expect(executive).toContain('values.push(input.limit + 1);');
    // Calendar pages the pool read-execute transport on the
    // (due_date,id) cursor (page size 500 capped by the remaining
    // packet total), so each execute stays under the 500-row cap
    // while the packet total (cursor+limit+1, max 10201) holds.
    expect(calendar).toContain('nativeSalesReadRows<Row>(kind,[...binds,due,due,cursor,size])');
    expect(calendar).toContain('Math.min(500,facts.value11-rows.length)');
    expect(calendar).not.toContain('nativeSalesReadAll');
    // Package settlement reads run inside the asserted active transaction
    // after source locks on the caller's unit; they stay plan-only.
    expect(obligations).toContain("nativeSalesReadAll<{kind:string;id:string;fact:unknown;pending:boolean}>(kind,[_companyId],database)");
    // Pricing resolver reads stay inside the commerce purchased-command
    // transaction at the same call site, but execute on the Holding pool:
    // active lists are LIMIT 1 and items filter to the ordered products.
    expect(pricing).toContain("nativeSalesReadRows<Row>('sales_rd_pricing_items_by_list_products',[id,distinct.join(',')])");
    expect(pricing).not.toContain('nativeSalesReadAll');
    expect(pricing).not.toContain('nativeSalesReadFirst');
  });

  test('evidence prefix and notification-by-fulfillment kinds are literals, transport consts gone', () => {
    expect(transport).not.toContain("export const SALES_RD_FOLLOWUP_EVIDENCE_PREFIX = 'sales_rd_followup_evidence_prefix';");
    expect(transport).not.toContain("export const SALES_RD_NOTIFICATION_BY_FULFILLMENT = 'sales_rd_notification_by_fulfillment';");
    expect(executive).toContain("'sales_rd_followup_evidence_purchase_read' : 'sales_rd_followup_evidence_purchase_deny'");
    expect(executive).toContain("'sales_rd_followup_evidence_true'");
    expect(executive).not.toContain("nativeSalesPlan('sales_rd_followup_evidence_prefix',[])");
    expect(executive).not.toContain("${evidencePrefix}");
    expect(executive).not.toContain("nativeSalesPlan('sales_rd_followup_evidence_prefix',[])");
    expect(executive).toContain('salesFollowupMetricSource(db,actor)');
    expect(executive).not.toContain('SALES_RD_FOLLOWUP_EVIDENCE_PREFIX');
    expect(workflowNotification).toContain("nativeSalesReadRows<{id:string}>('sales_rd_notification_by_fulfillment',[fulfillmentId])");
    expect(workflowNotification).not.toContain('SALES_RD_NOTIFICATION_BY_FULFILLMENT');
  });

  test('fam13 census: sales TS files/lines pinned, word SELECT split 0; guard-split-1, lock-split-0', () => {
    expect(transport).not.toContain('nativeSalesReadFirst');
    let files = 0;
    let lines = 0;
    let selects = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          files += 1;
          lines += text.split('\n').length - (text.endsWith('\n') ? 1 : 0);
          selects += text.split(/\bSELECT\b/).length - 1;
        }
      }
    };
    walk(srcRoot);
    expect(files).toBe(50);
    expect(lines).toBe(1536);
    expect(selects).toBe(0);
    // guard-split-1: one retained sync guard contract, five binds.
    const guardText = read('sales-guard-plans.json');
    expect(guardText).toHaveLength(180);
    const guards = JSON.parse(guardText) as Record<string, string>;
    expect(Object.keys(guards)).toEqual(['sales_guard_price_list_active']);
    expect(guards.sales_guard_price_list_active!.split('?').length - 1).toBe(5);
    // lock-split-0: two retained sync lock contracts, zero binds each.
    const lockText = read('sales-lock-plans.json');
    expect(lockText).toHaveLength(528);
    const locks = JSON.parse(lockText) as Record<string, string>;
    expect(Object.keys(locks).sort()).toEqual(['sales_lock_package_obligations', 'sales_lock_price_list_sources']);
    for (const sql of Object.values(locks)) {
      expect(sql.split('LOCK TABLE').length - 1).toBe(1);
      expect(sql.split('?').length - 1).toBe(0);
    }
  });
});
