import { readFileSync } from 'node:fs';
import { describe, expect, test } from 'vitest';

// Lane 611 P1 cutover pins: the sole-consumer POS_EXEC_* / POS_LOCK_* consts
// exported by the native read bridges are deleted; each former consumer now
// carries the exact wire literal at its sole call site.
const adapter = (name: string) =>
  readFileSync(new URL(`../../../modules/pos/server/src/adapters/${name}`, import.meta.url), 'utf8');

const EXEC_NAMES = [
  'POS_EXEC_POS_SALES_STATUS_KIND',
  'POS_EXEC_POS_SALES_BRANCH_KIND',
  'POS_EXEC_POS_SALES_MONTH_KIND',
  'POS_EXEC_NET_POS_SALES_BRANCH_KIND',
  'POS_EXEC_NET_POS_SALES_MONTH_KIND',
  'POS_EXEC_POS_PAYMENT_MIX_BRANCH_KIND',
  'POS_EXEC_POS_PAYMENT_MIX_MONTH_KIND',
  'POS_EXEC_POS_PAYMENT_MIX_DEFAULT_KIND',
];
const LOCK_NAMES = [
  'POS_LOCK_ATTACHMENT_READ_SOURCES',
  'POS_LOCK_COMMERCE_ATTACHMENT_SOURCES',
  'POS_LOCK_FINANCE_RECORD_SOURCES',
  'POS_LOCK_INITIAL_PHYSICAL_STOCK_ACCOUNTING',
  'POS_LOCK_STARTUP_SOURCES',
];
const CONSUMERS = [
  'executive-metric-projections.ts',
  'attachment-read-sources.ts',
  'commerce-attachment-sources.ts',
  'finance-record-sources.ts',
  'initial-physical-stock-sources.ts',
  'startup-sources.ts',
];

describe('POS native bridge const cutover (lane 611)', () => {
  test('executive metric consumer carries the exact pos_read_exec_metric literals', () => {
    const exec = adapter('executive-metric-projections.ts');
    expect(exec).toContain(
      'breakdown === "status" ? "pos_read_exec_metric_pos_sales_status" : breakdown === "branch" ? "pos_read_exec_metric_pos_sales_branch" : "pos_read_exec_metric_pos_sales_month"',
    );
    expect(exec).toContain(
      'breakdown === "branch" ? "pos_read_exec_metric_net_pos_sales_branch" : "pos_read_exec_metric_net_pos_sales_month"',
    );
    expect(exec).toContain(
      'breakdown === "branch" ? "pos_read_exec_metric_pos_payment_mix_branch" : breakdown === "month" ? "pos_read_exec_metric_pos_payment_mix_month" : "pos_read_exec_metric_pos_payment_mix_default"',
    );
  });

  test('lock consumers carry the exact pos_lock literals at their sole call sites', () => {
    expect(adapter('attachment-read-sources.ts')).toContain(
      "nativePosLock('pos_lock_attachment_read_sources',database)",
    );
    expect(adapter('commerce-attachment-sources.ts')).toContain(
      "nativePosLock('pos_lock_commerce_attachment_sources',database)",
    );
    expect(adapter('finance-record-sources.ts')).toContain(
      'nativePosLock("pos_lock_finance_record_sources",database)',
    );
    expect(adapter('initial-physical-stock-sources.ts')).toContain(
      "nativePosLockContract('pos_lock_initial_physical_stock_accounting',database)",
    );
    expect(adapter('startup-sources.ts')).toContain(
      "nativePosLockContract('pos_lock_startup_sources',database)",
    );
  });

  test('deleted const names are absent from both bridges and every former consumer', () => {
    for (const bridge of ['native-pos-core-statement.ts', 'native-pos-lock.ts']) {
      const source = adapter(bridge);
      for (const name of [...EXEC_NAMES, ...LOCK_NAMES]) {
        expect(source, `${bridge} must not mention ${name}`).not.toContain(name);
      }
    }
    for (const consumer of CONSUMERS) {
      const source = adapter(consumer);
      for (const name of [...EXEC_NAMES, ...LOCK_NAMES]) {
        expect(source, `${consumer} must not mention ${name}`).not.toContain(name);
      }
    }
  });
});
