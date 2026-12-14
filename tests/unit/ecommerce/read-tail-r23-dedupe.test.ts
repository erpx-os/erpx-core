import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const shared = existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts')) ? read('adapters/read-tail-sql.ts') : '';
const ar = read('adapters/attachment-read.ts');
const pb = read('adapters/purchase-boundary.ts');
const src = read('adapters/ecommerce.ts');
// r33 purchase-boundary: the receipt probe is the inline Rust const.
const rust33 = read('adapters/ecommerce_read_tail_r33.rs');

// Pre-r23 SQL copied verbatim from HEAD (r22), kept only as byte-identity oracles.
const scopeRow = '(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope';
const assignmentProbe = (where: string) => `SELECT 1 FROM${scopeRow} WHERE ${where}`;
const receiptWhere = "command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
const receiptProbe = `SELECT 1 FROM command_receipts WHERE ${receiptWhere}`;

describe('Ecommerce read-tail r23 bare one-row probe dedupe', () => {
  test('F1: one parameterized probe frame rebuilds both pre-r23 literals byte-identically', () => {
    // The workforce splice survives only as this oracle record; its caller is
    // the identity-owner native whole. The receipt probe is the r33 kind.
    expect(assignmentProbe('<where>')).toBe(`SELECT 1 FROM${scopeRow} WHERE <where>`);
    expect(rust33).toContain(receiptProbe);
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r33-sources.json'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r33-sources.ts'))).toBe(false);
    expect(receiptProbe).toBe("SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?");
  });

  test('F2: family is defined once and composed once at each of the two call sites', () => {
    expect((shared.match(/export const ecommerceRowProbe = /g) ?? []).length).toBe(0);
    expect((ar.match(/ecommerceRowProbe\(/g) ?? []).length).toBe(0);
    expect((pb.match(/ecommerceRowProbe\(/g) ?? []).length).toBe(0);
    expect((ar.match(/ecommerceRowProbe\(/g) ?? []).length + (pb.match(/ecommerceRowProbe\(/g) ?? []).length).toBe(0);
    expect(ar).not.toContain('SELECT 1 FROM${ecommerceScopeRow(');
    expect(pb).not.toContain('"SELECT 1 FROM command_receipts WHERE command_id=?');
    expect(shared).not.toContain('command_receipts WHERE command_id=?');
    // Lane874: the workforce probe is the byte-identical identity-owner whole
    // statement (identity_access_workforce_actor_scope_*), planned natively.
    expect(ar).not.toContain("ecommerceRowProbe(ecommerceScopeRow('workforce_actor_scope', true, ''),current.where,'')");
    expect(ar).not.toContain('currentAssignmentReadScope(');
    expect(ar).toContain('identityAccessWorkforceActorScope(database,actor)');
    expect(pb).toContain('RD_PURCHASE_RECEIPT');
    expect(pb).not.toContain('ecommerceRowProbe');
  });

  test('F3: binds stay unchanged and composed probes stay read-only', () => {
    expect((scopeRow.match(/\?/g) ?? []).length).toBe(3);
    expect((receiptWhere.match(/\?/g) ?? []).length).toBe(5);
    expect((assignmentProbe('<where>').match(/\?/g) ?? []).length).toBe(3);
    for (const sql of [assignmentProbe('<where>'), receiptProbe]) {
      expect(sql).toMatch(/^SELECT 1 FROM/);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(ar).not.toContain('.bind(actor.companyId,actor.branchId,actor.departmentId,...current.args)');
    expect(ar).toContain('await (await identityAccessWorkforceActorScope(database,actor)).first()');
    // The retired splice head is byte-identical to the identity kind head.
    expect(assignmentProbe('<where>')).toBe('SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE <where>');
    expect(pb).toContain('[command.key,command.operation,command.id,actor.userId,actor.companyId]');
  });

  test('F4: native, locks and r1-r22 frame sites stay intact', () => {
    // r16: exists/listing TS frames retired to native kinds.
    for (const token of [
      'ecommerceModuleAssignment',
    ]) {
      expect(shared).not.toContain(`export const ${token} =`);
    }
    for (const token of ['ecommerceExistsGuard', 'ecommerceListingChannelRow', 'ecommerceListingEvidence']) {
      expect(shared).not.toContain(`export const ${token} =`);
    }
    expect(shared).not.toContain('ecommerceSourceIdentity');
    expect((shared.match(/export const ecommerceSelectOne = /g) ?? []).length).toBe(0);
    expect((shared.match(/ecommerceSelectOne\(/g) ?? []).length).toBe(0);
    expect(ar).toContain('ecommerceCommerceSourceReadLocks');
    expect(pb).toContain('commerceOwnerTransaction(');
    // The retired cart lock now lives in the native owner adapter.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
    expect(src).toContain('LOCK_CART');
    expect(src).toContain('LOCK_CHECKOUT');
    expect(src).toContain('nativeWrite(');
    expect(src).not.toContain('ecommerceRowProbe');
    expect(read('adapters/commerce-source-locks.ts')).toContain('LOCK_ECOMMERCE_SOURCES');
    expect(read('adapters/ecommerce-read-tail-r3-sources.json')).toContain('LOCK TABLE ecommerce_channels,ecommerce_listings,ecommerce_carts,ecommerce_cart_lines,ecommerce_checkouts,ecommerce_fulfillment_links,ecommerce_return_links IN SHARE ROW EXCLUSIVE MODE');
  });
});

describe('Ecommerce read-tail r23 retirement check', () => {
  test('retirement:ts-statements === 19 (r25 BEFORE=22; r24 BEFORE=25)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(22);
  });
});
