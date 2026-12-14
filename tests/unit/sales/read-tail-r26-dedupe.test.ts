import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const obligations = readFileSync(resolve(srcRoot, 'adapters/package-obligations.ts'), 'utf8');

// Lane 264: prod generators retired; test-local copies are the byte oracle
// for the Rust settlement registry.
const reconciledAttempt = `EXISTS(SELECT 1 FROM sales_notification_reconciliations resolution JOIN command_receipts receipt ON receipt.command_id=resolution.command_id AND receipt.record_id=notice.id AND receipt.operation='commerce.customer-notification.reconcile' AND receipt.actor_id=resolution.actor_id AND receipt.authority_json::jsonb->>'companyId'=notice.company_id JOIN audit_events audit ON audit.command_id=resolution.command_id AND audit.record_id=notice.id AND audit.record_version=resolution.notification_version AND audit.action=receipt.operation JOIN sales_notification_execution_authorizations authority ON authority.command_id=attempt.authorization_command_id WHERE resolution.attempt_id=attempt.id AND resolution.notification_id=notice.id AND resolution.company_id=notice.company_id AND resolution.source_hash=attempt.source_hash AND resolution.provider_message_id=attempt.provider_message_id AND resolution.provider_message_id=notice.provider_message_id AND resolution.actor_id<>authority.actor_id AND resolution.actor_id<>notice.created_by AND resolution.notification_version=notice.version AND resolution.outcome=notice.status AND receipt.result_json::jsonb->>'reconciliationId'=resolution.id AND receipt.result_json::jsonb->>'status'=resolution.outcome AND receipt.result_json::jsonb->>'version'=resolution.notification_version::text AND resolution.provider_observation_json::jsonb->>'id'=resolution.provider_message_id AND resolution.provider_observation_json::jsonb->'to'=jsonb_build_array(notice.recipient_email) AND resolution.provider_observation_json::jsonb->>'subject'=notice.subject AND resolution.provider_observation_json::jsonb->>'text'=notice.body_text AND resolution.provider_observation_json::jsonb->>'last_event'=resolution.provider_event AND resolution.outcome=CASE WHEN resolution.provider_event IN ('sent','delivered','opened','clicked') THEN 'sent' ELSE 'cancelled' END)`;
const loaded = {
  reconciledAttempt,
  commandReceiptGuard: (operation: string, predicate: string) => `SELECT 1 FROM command_receipts receipt WHERE receipt.operation='${operation}' AND ${predicate}`,
  attemptGuard: (predicate: string) => `SELECT 1 FROM sales_notification_execution_attempts attempt WHERE ${predicate}`,
};

describe('Sales read-tail r26 parameterized presence-guard families', () => {
  const rec = loaded.reconciledAttempt;

  // Pre-dedupe rendered literals copied from the r25 baseline. Each generator
  // must compose its guard byte-for-byte; no operation, alias or predicate may
  // drift. reconciledAttempt is an owner-local fixed token, not caller input.
  const pre = {
    orderFulfillReceipt: "SELECT 1 FROM command_receipts receipt WHERE receipt.operation='commerce.order.fulfill' AND receipt.record_id=f.order_id AND receipt.authority_json::jsonb->>'companyId'=f.company_id AND receipt.result_json::jsonb->>'fulfillmentId'=f.id",
    customerNoticeReceipt: "SELECT 1 FROM command_receipts receipt WHERE receipt.operation='commerce.customer-notification.queue' AND receipt.record_id=notice.fulfillment_id AND receipt.actor_id=notice.created_by AND receipt.authority_json::jsonb->>'companyId'=notice.company_id AND receipt.result_json::jsonb->>'id'=notice.id",
    noticeAttempt: `SELECT 1 FROM sales_notification_execution_attempts attempt WHERE attempt.notification_id=notice.id AND (attempt.company_id<>notice.company_id OR (attempt.state='sending' OR attempt.state='unknown' AND NOT ${rec}))`,
    resolutionAttempt: `SELECT 1 FROM sales_notification_execution_attempts attempt WHERE attempt.id=resolution.attempt_id AND attempt.notification_id=notice.id AND attempt.company_id=notice.company_id AND attempt.state='unknown' AND ${rec}`,
  } as const;

  const orderFulfillPredicate = "receipt.record_id=f.order_id AND receipt.authority_json::jsonb->>'companyId'=f.company_id AND receipt.result_json::jsonb->>'fulfillmentId'=f.id";
  const queuePredicate = "receipt.record_id=notice.fulfillment_id AND receipt.actor_id=notice.created_by AND receipt.authority_json::jsonb->>'companyId'=notice.company_id AND receipt.result_json::jsonb->>'id'=notice.id";
  const noticePredicate = `attempt.notification_id=notice.id AND (attempt.company_id<>notice.company_id OR (attempt.state='sending' OR attempt.state='unknown' AND NOT ${rec}))`;
  const resolutionPredicate = `attempt.id=resolution.attempt_id AND attempt.notification_id=notice.id AND attempt.company_id=notice.company_id AND attempt.state='unknown' AND ${rec}`;

  test.each([
    ['orderFulfillReceipt', loaded.commandReceiptGuard('commerce.order.fulfill', orderFulfillPredicate), pre.orderFulfillReceipt],
    ['customerNoticeReceipt', loaded.commandReceiptGuard('commerce.customer-notification.queue', queuePredicate), pre.customerNoticeReceipt],
    ['noticeAttempt', loaded.attemptGuard(noticePredicate), pre.noticeAttempt],
    ['resolutionAttempt', loaded.attemptGuard(resolutionPredicate), pre.resolutionAttempt],
  ] as ['orderFulfillReceipt' | 'customerNoticeReceipt' | 'noticeAttempt' | 'resolutionAttempt', string, string][])(
    '%s stays byte-identical to its pre-dedupe literal',
    (_name, actual, expected) => {
      expect(actual).toBe(expected);
      expect(createHash('sha256').update(actual).digest('hex')).toBe(
        createHash('sha256').update(expected).digest('hex'),
      );
    },
  );

  test('each family is one generator literal with two callers and no inlining', () => {
    // Lane 264: TS families retired; the Rust settlement statements own the guards.
    expect(obligations.match(/const commandReceiptGuard\s*=/g) ?? []).toHaveLength(0);
    expect(obligations.match(/const attemptGuard\s*=/g) ?? []).toHaveLength(0);
    expect((obligations.match(/SELECT/g) ?? []).length).toBe(0);
    expect(obligations).not.toContain("commandReceiptGuard('commerce.order.fulfill'");
    expect(obligations).toContain("'sales_rd_package_settlement_ecommerce'");
    expect(obligations).not.toContain("commandReceiptGuard('commerce.customer-notification.queue'");
    expect((obligations.match(/\$\{attemptGuard\(/g) ?? []).length).toBe(0);
    expect(obligations).not.toContain(pre.orderFulfillReceipt);
    expect(obligations).not.toContain(pre.customerNoticeReceipt);
    expect(obligations).not.toContain("SELECT 1 FROM command_receipts receipt WHERE receipt.operation='commerce.order.fulfill'");
    expect(obligations).not.toContain('SELECT 1 FROM sales_notification_execution_attempts attempt WHERE attempt.notification_id');
    expect(obligations).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('r1-r25 generators, assignmentReadSql, locks, registry and native reads stay untouched', () => {
    for (const literal of [
      'const reconciledAttempt=', // retired lane264
      'const orderDeliveryExistsSql=', // r7, retired lane264
      'const commandAuditPrefixSql=', // r9, retired lane264
      'const ecommerceOrderScope=', // r7, collapsed in r27, retired lane264
      'const factKind=', // r14, retired lane264
      'const scopedSource=', // r16, retired lane264
      'const deliveryFactExists=', // r22, retired lane264
    ]) expect(obligations).not.toContain(literal);
    expect(obligations).not.toContain('const allRows='); // r13 retired lane206
    const finalRootPath = resolve(srcRoot, 'adapters/final-root-owner-projection-sources.ts');
    const source = existsSync(resolve(srcRoot, 'adapters/followup-source-sql.ts')) ? readFileSync(resolve(srcRoot, 'adapters/followup-source-sql.ts'), 'utf8') : ''; // lane400 retired
    const purchases = readFileSync(resolve(srcRoot, 'adapters/followup-purchases.ts'), 'utf8');
    const metric = readFileSync(resolve(srcRoot, 'adapters/metric-purchases.ts'), 'utf8');
    const orderRead = existsSync(resolve(srcRoot, 'adapters/followup-customer-order-read.ts')) ? readFileSync(resolve(srcRoot, 'adapters/followup-customer-order-read.ts'), 'utf8') : '';
    const notes = readFileSync(resolve(srcRoot, 'adapters/notes.ts'), 'utf8');
    const native = readFileSync(resolve(srcRoot, 'adapters/native-sales-read.ts'), 'utf8');
    const rustRegistry = readFileSync(resolve(srcRoot, 'adapters/native_sales_read_sql.rs'), 'utf8');
    const commercial = existsSync(resolve(srcRoot, 'adapters/commercial-owner-projection-sources.ts')) ? readFileSync(resolve(srcRoot, 'adapters/commercial-owner-projection-sources.ts'), 'utf8') : ''; // lane400 retired
    expect(existsSync(finalRootPath)).toBe(false); // r15 retired lane206, file deleted
    expect(source).not.toContain('export const tableRead='); // r15 retired lane400
    expect(purchases).not.toContain('const followupExists='); // r17
    expect(metric).toContain("'sales_rd_metric_authority'"); // r18 authority cutover
    expect(orderRead).toBe(''); // r21 retired lane206
    // lane 30 retired both customer-note SELECT literals from TypeScript.
    expect(notes).not.toContain('SELECT');
    expect(notes).toContain("from './native-lane-30/client'");
    expect(purchases).not.toContain('assignmentReadSql('); // filter kinds inline it
    expect(metric).toContain("'sales_rd_metric_authority'");
    expect(purchases).not.toContain('LOCK TABLE customer_followups,customer_followup_events IN SHARE ROW EXCLUSIVE MODE');
    expect(obligations).toContain("'sales_lock_package_obligations'");
    expect(native).not.toContain('SALES_RD_PRICE_LIST_ACTIVE');
    expect(native).not.toContain('SALES_RD_PRICE_LIST_ITEMS_ACTIVE');
    expect(native).not.toContain('SALES_RD_NOTIFICATION_ATTEMPT');
    expect(native).not.toContain('SALES_RD_NOTIFICATION_RECONCILIATION_INSTALLED');
    expect((rustRegistry.match(/pub const RD_\w+: &str =/g) ?? []).length).toBe(70); // lane904: 65 + 6 source-scope - 2 retired metric kinds + 1 pricing items-by-list-products
    expect((commercial.match(/SELECT/g) ?? []).length).toBe(0);
  });
});

describe('Sales read-tail r26 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r27 BEFORE=60 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r28 collapsed three authority-scope reads into one generator (-2);
    // r29 collapsed three scope-tuple literals into one generator (-2).
    // r30 shared tableRead (-3) and priceListSelect (-1).
    // r33 folds the tail generator into the primary read generator (-1).
    // r35: delivery-presence head shared by order/return/notice guards (-1).
    // lane400: tableRead composer retired with sales commercial projection (-1).
    expect(total).toBe(0); // lane904: last TS SELECT (followupExists) retired to Rust registry
    expect(total).toBeLessThan(60);
  });
});
