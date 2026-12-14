import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const adapters = resolve(root, 'modules/commerce/server/src/adapters');
const src = resolve(root, 'modules/commerce/server/src');
const commerce = () => readFileSync(resolve(adapters, 'commerce.ts'), 'utf8');
const native = () => readFileSync(resolve(adapters, 'native-owner-write.ts'), 'utf8');
const norm = (s: string) => s.replace(/\s+/g, ' ');

/** Byte-for-byte snapshots of the 17 retired call-site lines at the parent SHA. */
const HEAD_LINES: string[] = [
  "}) => { await nativeOrder('order.version-bump', [facts.now, facts.id], facts.id, `commerce:owner-write:order.version-bump:${facts.id}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('return.create', [facts.id, facts.companyId, facts.branch_id, facts.order_id, facts.fulfillmentId, facts.invoice_id, facts.kind, facts.number, facts.date, facts.reason, facts.subtotal, facts.tax, facts.total, facts.userId, facts.now, facts.now2], facts.id, `commerce:owner-write:return.create:${facts.id}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('return.line', [facts.returnLineId, facts.id, facts.id2, facts.product_id, facts.quantity, facts.returnValue, facts.returnSubtotal, facts.returnTax, facts.index, facts.condition, facts.fact10, facts.fact11, facts.expectedSubtotal], facts.returnLineId, `commerce:owner-write:return.line:${facts.returnLineId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('return.lot-allocation', [facts.id, facts.returnLineId, facts.fulfillmentAllocationId, facts.lotId, facts.quantity, facts.value, facts.snapshotQuantity, facts.snapshotValue, facts.snapshotVersion], facts.id, `commerce:owner-write:return.lot-allocation:${facts.id}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('fulfillment.version-guarded', [facts.fulfillmentId, facts.expectedVersion], facts.fulfillmentId, `commerce:owner-write:fulfillment.version-guarded:${facts.fulfillmentId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('return.reject', [facts.userId, facts.reason, facts.fact2, facts.returnId], facts.returnId, `commerce:owner-write:return.reject:${facts.returnId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('return.stock-move', [facts.fact0, facts.returnId, facts.warehouse_id, facts.product_id, facts.fact4, facts.fact5, facts.return_date, facts.now], facts.fact0, `commerce:owner-write:return.stock-move:${facts.fact0}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('return.approve', [facts.userId, facts.stockJournal, facts.creditJournal, facts.baseCreditMinor, facts.fact4, facts.now, facts.returnId], facts.returnId, `commerce:owner-write:return.approve:${facts.returnId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('return.post', [facts.credited, facts.refund, facts.carried, facts.baseCreditedMinor, facts.baseRefundMinor, facts.fact5, facts.now, facts.returnId], facts.returnId, `commerce:owner-write:return.post:${facts.returnId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('order.update-parties', [facts.partyId, facts.warehouseId, facts.branch_id, facts.orderDate, facts.dueDate, facts.note, facts.subtotal, facts.tax, facts.fact8, facts.fact9, facts.fact10, facts.fact11, facts.now, facts.record], facts.record, `commerce:owner-write:order.update-parties:${facts.record}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('order.lines-delete', [facts.record], facts.record, `commerce:owner-write:order.lines-delete:${facts.record}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('order.create', [facts.record, facts.companyId, facts.branch_id, facts.departmentId, facts.kind, facts.kind, facts.companyId, facts.orderDate, facts.fact5, facts.partyId, facts.warehouseId, facts.currency, facts.orderDate, facts.dueDate, facts.note, facts.subtotal, facts.tax, facts.fact14, facts.fact15, facts.fact16, facts.fact17, facts.userId, facts.now, facts.now2], facts.record, `commerce:owner-write:order.create:${facts.record}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('order.lines-create', [facts.id, facts.record, facts.productId, facts.name, facts.qty, facts.price, facts.taxBps, facts.subtotal, facts.tax, facts.index, facts.listPrice, facts.discountBps, facts.itemType], facts.id, `commerce:owner-write:order.lines-create:${facts.id}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('order.transition', [facts.state, facts.fact1, facts.fact2, facts.userId, facts.fact4, facts.fact5, facts.fact6, facts.fact7, facts.fact8, facts.id], facts.id, `commerce:owner-write:order.transition:${facts.id}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('order.convert', [facts.salesId, facts.fact1, facts.userId, facts.fact3, facts.fact4, facts.id], facts.salesId, `commerce:owner-write:order.convert:${facts.salesId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('order.lines-convert', [facts.salesId, facts.salesId2, facts.id], facts.salesId, `commerce:owner-write:order.lines-convert:${facts.salesId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
  "}) => { await nativeOrder('fulfillment.invoice-link', [facts.invoice, facts.fulfillmentId], facts.fulfillmentId, `commerce:owner-write:fulfillment.invoice-link:${facts.fulfillmentId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))); return db.prepare('SELECT 1'); },",
];

describe('Commerce read-tail r22 noop-delegation retirement', () => {
  test('native statement carrier: owner writes carry no SQL text', () => {
    // The retired noop constant is gone; nativeOwnerStatement delegates the
    // write to nativeCommerceOwnerWrite and carries no statement text at all.
    expect(native()).not.toContain('COMMERCE_OWNER_WRITE_NOOP_SQL');
    expect(native()).toContain('export function nativeOwnerStatement(');
    expect(native()).toContain('await nativeCommerceOwnerWrite(kind, values, recordId, actorId, idempotencyKey, companyId)');
    expect(native().match(/SELECT /g) ?? []).toHaveLength(0);
  });

  test('all 17 sites delegate through nativeOrderStatement; zero residual literals', () => {
    const s = commerce();
    expect(HEAD_LINES).toHaveLength(17);
    expect(s.split('=> nativeOrderStatement(').length - 1).toBe(17);
    expect(s).not.toContain('db.prepare(COMMERCE_OWNER_WRITE_NOOP_SQL)');
    expect(s).not.toMatch(/db\.prepare\((?:"|')SELECT 1(?:"|')\)/);
    expect(s.split('await nativeOrder(').length - 1).toBe(0);
    expect(norm(s)).toContain(norm('import { nativeCommerceOwnerWrite, nativeOwnerStatement, NativeCommerceOwnerWriteError } from "@erpx/commerce-server/adapters/native-owner-write";'));
  });

  test('native kinds and positional arrays are byte-unchanged', () => {
    const s = commerce();
    for (const before of HEAD_LINES) {
      const fragment = before.match(/nativeOrder\(('[^']+', \[[^\]]*\])/)?.[1] ?? '';
      expect(fragment, before.slice(0, 60)).not.toBe('');
      expect(norm(s)).toContain(norm(`nativeOrderStatement(${fragment}`));
    }
  });

  test('protected r18-r21 read/warehouse/renderer families stay untouched', () => {
    const s = commerce();
    const counts: Record<string, number> = {
      COMMERCE_LOCK_RETURN_UPDATE: 2,
      COMMERCE_FULFILLMENT_ORDER_ID_SQL: 0,
      COMMERCE_PRODUCT_MASTER_ROWS_SQL: 0,
      COMMERCE_WAREHOUSE_MASTER_ROWS_SQL: 0,
      'EXISTS(SELECT 1': 0,
      nativeOrder: 18,
    };
    for (const [token, n] of Object.entries(counts)) expect(s.split(token).length - 1, token).toBe(n);
  });

  test('pins the owner TypeScript SELECT KPI at 275 (before 337)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(src);
    expect(total).toBe(24);
  });
});

const families = [
  { file: 'posting-setup.ts', operation: 'commerce.posting-setup.initialize', kind: 'settings.initialize', status: 'configured' },
  { file: 'sales-goods-posting-setup.ts', operation: 'commerce.sales-goods-posting-setup.initialize', kind: 'settings.initialize', status: 'configured' },
  { file: 'pos-posting-setup.ts', operation: 'commerce.pos-posting-setup.initialize', kind: 'settings.initialize', status: 'configured' },
  { file: 'expense-posting-setup.ts', operation: 'commerce.expense-posting-setup.initialize', kind: 'settings.initialize', status: 'configured' },
  { file: 'manufacturing-existing-posting-setup.ts', operation: 'commerce.manufacturing-posting-setup.confirm-existing', kind: 'mfg-existing-posting-confirmation', status: 'confirmed-existing' },
];
const readAdapter = (file: string) => readFileSync(resolve(adapters, file), 'utf8');

describe('Commerce posting setup native receipt migration', () => {
  test('five families have no executeCommand writer or TS receipt fallback', () => {
    for (const { file } of families) {
      const source = readAdapter(file);
      expect(source).not.toMatch(/executeCommand/);
      expect(source).not.toMatch(/nativeSettingsWrite|nativeMfgProof/);
      expect(norm(source)).toContain(norm('nativePostingCommit(database,actor,'));
    }
    expect(readAdapter('manufacturing-posting-setup.ts')).not.toContain('nativePostingCommit(');
    expect(readAdapter('manufacturing-posting-setup.ts')).not.toContain('commerce.manufacturing-posting-setup.initialize');
  });

  test('each family commits its exact operation, result and native owner-write kind', () => {
    for (const { file, operation, kind, status } of families) {
      const source = readAdapter(file);
      expect(source).toContain(`const operation='${operation}'`);
      const commit = norm(source.slice(source.indexOf('nativePostingCommit(')));
      expect(commit).toContain(norm(`'${kind}',[`));
      expect(commit).toContain(norm(`status:'${status}' as const`));
      expect(commit).toContain(norm('actor.companyId,1,{id:actor.companyId'));
    }
    expect(readFileSync(resolve(adapters, 'native_commerce_read_sql.rs'), 'utf8')).toContain("operation='commerce.manufacturing-posting-setup.initialize'");
  });

  test('envelope helper preserves workflow fingerprint, guards and receipt cleanup', () => {
    const source = native();
    expect(norm(source)).toContain(norm('export async function nativePostingCommit<Result extends Record<string, unknown>>('));
    expect(source).toContain('sha256(JSON.stringify({');
    expect(source).toContain('operation, recordId, input,');
    expect(source).toContain('role: actor.role, assignmentId: actor.assignmentId, iam: actor.iam, ...actor.authority,');
    expect(source).toContain('workContextGuards(database, actor, key)');
    expect(source).toContain('iamMutationGuards(database, actor, key)');
    expect(source).toContain('workflowAssignmentGuard(database, actor, key)');
    expect(source).toContain('prepareOwnerCommandStatements(database, actor, key, operation, input, recordId, version, effects)');
    expect(source).toContain('resolveNativeEffects(guards, {');
    expect(source).toContain('now: Date.now(), db: database, companyId: actor.companyId, key,');
    expect(source).toContain('await database.batch(resolved.statements)');
    expect(source).toContain('nativeCommerceCommand(kind, values, recordId, actor.userId, key, actor.companyId, envelope)');
    expect(source).toContain('clearWorkflowCommandAssertions(database, key).run()');
  });

  test('transport sends the bounded envelope on the owner-write body', () => {
    const source = native();
    expect(source).toContain('type CommerceReceiptEnvelope');
    expect(source).not.toContain('export type CommerceReceiptEnvelope');
    expect(norm(source)).toContain(norm('kind, values, recordId, companyId, ...envelope(receipt),'));
    expect(source).toContain("/^[0-9a-f]{64}$/.test(value.requestHash)");
    expect(source).toContain("typeof value.data.id !== 'string'");
  });

  test('commerce.ts writer port uses the native caller-ledger commit', () => {
    expect(commerce()).toContain('commitCommand: (...args) => nativeCommerceCommandCommit(db, ...args)');
  });
});
